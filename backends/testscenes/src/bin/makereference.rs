//==============================================================================
//! 기준 뜨기. (맥의 OpenGL 로 장면을 모두 그려 그림첩으로 묶고, 장면의 셰이더를 SPIR-V 와 DXIL 로 굽는다)
//! - 사용: `makereference <폴더> --shaderbaker <도구의 경로> --dxc <dxc 의 경로>`. 도구를 주지 않으면 그림만 뜨고, dxc 를 주지 않으면 SPIR-V 만 굽는다.
//! - 창을 띄우지 않는다. 맥이 아니면 하는 일이 없다.
//==============================================================================
#[cfg(target_os = "macos")]
mod maker {
	use glow::HasContext;
	use std::path::{Path, PathBuf};
	use testscenes::graphics::draw_scenes;
	use testscenes::opengl::create_opengl;
	use testscenes::reference::Reference;
	use testscenes::space::draw_space_scenes;
	use testscenes::{list_device_scenes, list_program_sources, Album};
	use vanilla::core::colorspace::ColorSpace;
	use vanilla::graphicsdevice::gldevice::GlDevice;
	use vanilla::graphicsdevice::shaderpack::record::write_program_sources;
	use vanilla::Graphic;

	/// 사용법.
	const USAGE: &str = "사용: makereference <폴더> [--shaderbaker <도구의 경로> [--dxc <dxc 의 경로>]]";

	//==============================================================================
	/// 셰이더 굽기.
	//==============================================================================
	fn bake_shaders(source_folder: &Path, output_path: &Path, baker_path: &Path, target_name: &str, compiler_path: Option<&Path>) -> Result<(), String> {
		// 정점 묶음의 장면이 16 비트 정수로 넣는 실수 속성.
		let mut command = std::process::Command::new(baker_path);
		command.arg(source_folder).arg("--output").arg(output_path).args(["--target", target_name, "--integer-attribute", "jointNumbers"]);
		if let Some(compiler_path) = compiler_path {
			command.arg("--dxc").arg(compiler_path);
		}
		let output = command.output().map_err(|error| format!("{} 을 부르지 못했다. ({})", baker_path.display(), error))?;
		print!("{}", String::from_utf8_lossy(&output.stdout));
		if output.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&output.stderr).into_owned()) }
	}

	//==============================================================================
	/// 명령줄대로 뜨기.
	//==============================================================================
	pub fn run() -> Result<(), String> {
		let mut folder: Option<PathBuf> = None;
		let (mut baker_path, mut compiler_path): (Option<PathBuf>, Option<PathBuf>) = (None, None);
		let mut argument_list = std::env::args().skip(1);
		while let Some(argument) = argument_list.next() {
			match argument.as_str() {
				"--shaderbaker" => {
					baker_path = argument_list.next().map(PathBuf::from);
				}
				"--dxc" => {
					compiler_path = argument_list.next().map(PathBuf::from);
				}
				_ => {
					folder = Some(PathBuf::from(argument));
				}
			}
		}
		let folder = folder.ok_or(USAGE)?;
		let source_folder = std::env::temp_dir().join(format!("vanilla-testscenes-{}", std::process::id()));
		std::fs::create_dir_all(&folder).map_err(|error| format!("{} 을 짓지 못했다. ({})", folder.display(), error))?;
		// 2D 와 3D 그리기가 짓는 셰이더는 엔진이 적는다. (첫 프로그램을 짓기 앞에 정한다)
		std::env::set_var("VANILLA_SHADER_RECORD_PATH", &source_folder);
		let mut reference = Reference::default();
		let device = GlDevice::new(create_opengl());
		for scene in list_device_scenes() {
			let album = Album::default();
			(scene.draw)(&device, &album);
			println!("{} | 그림 {}", scene.name, album.picture_list.borrow().len());
			reference.album_list.push((scene.name, album));
		}
		for [label, vertex_source, fragment_source] in list_program_sources() {
			write_program_sources(&source_folder, &label, &vertex_source, &fragment_source)?;
		}
		let opengl = create_opengl();
		// 데스크탑의 엔진과 같게 둔다.
		// SAFETY: 이 스레드에 걸린 컨텍스트다.
		unsafe {
			opengl.disable(glow::FRAMEBUFFER_SRGB);
		}
		let mut graphic = Graphic::new(opengl, false, ColorSpace::Gamma)?;
		for (name, sample_count) in [("2D 표본 하나", 0), ("2D 표본 넷", 4)] {
			let album = draw_scenes(&mut graphic, sample_count);
			println!("{} | 그림 {}", name, album.picture_list.borrow().len());
			reference.album_list.push((String::from(name), album));
		}
		let album = draw_space_scenes(&mut graphic);
		println!("3D | 그림 {}", album.picture_list.borrow().len());
		reference.album_list.push((String::from("3D"), album));
		reference.save(&folder.join("pictures.bin"))?;
		if let Some(baker_path) = baker_path {
			bake_shaders(&source_folder, &folder.join("spirv.shaderpack"), &baker_path, "spirv", None)?;
			if let Some(compiler_path) = compiler_path {
				bake_shaders(&source_folder, &folder.join("dxil.shaderpack"), &baker_path, "dxil", Some(&compiler_path))?;
			}
		}
		std::fs::remove_dir_all(&source_folder).map_err(|error| error.to_string())
	}
}

//==============================================================================
/// 시작.
//==============================================================================
fn main() {
	#[cfg(target_os = "macos")]
	if let Err(error) = maker::run() {
		eprintln!("{}", error);
		std::process::exit(1);
	}
}
