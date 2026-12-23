//==============================================================================
//! 라이트맵과 라이트 프로브 굽는 명령줄.
//! - 사용:
//!   ```text
//!   cargo run --release -p vanilla-engine-lightbaker -- <장면.json> --out <낼 폴더> [--threads <수>] [--samples <수>] [--bounces <수>] [--points <자리.json>] [--quiet]
//!   ```
//!   - 장면.json: 두 엔진의 LightBakeScene 이 쓴 자료. (toJsonText, to_json_text) 자료의 파일 이름은 그 파일이 든 폴더에서의 자리다.
//!   - --threads: 스레드 수. (처음은 기계의 코어 수, 몇으로 해도 결과는 바이트까지 같다)
//!   - --samples, --bounces: 자료의 설정 대신 쓸 텍셀마다의 표본과 튕기는 수. (빠르게 미리 볼 때)
//!   - --points: 확인용. 자리 목록([{ position, normal }])마다 라이트맵과 거르기를 거치지 않은 답을 재어 points.json 에 쓴다. (irradiance 는 받는 빛 ÷ π)
//! - 결과 폴더는 두 엔진의 LightmapBake 가 그대로 읽는다. (output.rs 의 머리말)
//==============================================================================
use lightbaker::vector::Vector;
use lightbaker::{bake_scene, measure_points, write_result, BakeScene};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

/// 사용법.
const USAGE: &str = "사용: lightbaker <장면.json> --out <낼 폴더> [--threads <수>] [--samples <수>] [--bounces <수>] [--points <자리.json>] [--quiet]";

/// 자리마다의 답을 재는 표본 수.
const POINT_SAMPLE_COUNT: u32 = 65536;

//==============================================================================
/// 자리 목록의 답을 재어 쓰기.
//==============================================================================
fn write_points(scene: &BakeScene, points_path: &Path, output_folder: &Path, thread_count: usize) -> Result<(), String> {
	let text = std::fs::read_to_string(points_path).map_err(|error| format!("{} 을 읽지 못했다. ({})", points_path.display(), error))?;
	let data: Value = serde_json::from_str(&text).map_err(|error| format!("자리 목록이 JSON 이 아니다. ({})", error))?;
	let read_vector = |value: &Value| Vector::from_array(std::array::from_fn(|axis| value[axis].as_f64().unwrap_or(0.0)));
	let mut value_list = data.as_array().cloned().ok_or("자리 목록은 배열이다.")?;
	let point_list: Vec<(Vector, Vector)> = value_list.iter().map(|value| (read_vector(&value["position"]), read_vector(&value["normal"]).normalize())).collect();
	for (value, irradiance) in value_list.iter_mut().zip(measure_points(scene, &point_list, POINT_SAMPLE_COUNT, thread_count)) {
		value["irradiance"] = json!(irradiance.to_array());
	}
	std::fs::write(output_folder.join("points.json"), Value::from(value_list).to_string()).map_err(|error| format!("points.json 을 쓰지 못했다. ({})", error))
}

//==============================================================================
/// 명령줄을 읽고 굽기.
//==============================================================================
fn run() -> Result<(), String> {
	let mut scene_path: Option<PathBuf> = None;
	let mut output_folder: Option<PathBuf> = None;
	let mut thread_count = std::thread::available_parallelism().map_or(1, |count| count.get());
	let mut sample_count: Option<u32> = None;
	let mut bounce_count: Option<u32> = None;
	let mut points_path: Option<PathBuf> = None;
	let mut is_quiet = false;
	let mut argument_list = std::env::args().skip(1);
	while let Some(argument) = argument_list.next() {
		let mut read_value = || argument_list.next().ok_or_else(|| format!("{} 뒤에 값이 없다.\n{}", argument, USAGE));
		let parse_count = |value: String| value.parse::<u32>().map_err(|_| format!("수가 아니다: {}\n{}", value, USAGE));
		match argument.as_str() {
			"--out" => {
				output_folder = Some(PathBuf::from(read_value()?));
			}
			"--threads" => {
				thread_count = parse_count(read_value()?)?.max(1) as usize;
			}
			"--samples" => {
				sample_count = Some(parse_count(read_value()?)?.max(1));
			}
			"--bounces" => {
				bounce_count = Some(parse_count(read_value()?)?);
			}
			"--points" => {
				points_path = Some(PathBuf::from(read_value()?));
			}
			"--quiet" => {
				is_quiet = true;
			}
			_ if !argument.starts_with("--") && scene_path.is_none() => {
				scene_path = Some(PathBuf::from(&argument));
			}
			_ => {
				return Err(format!("모르는 인자다: {}\n{}", argument, USAGE));
			}
		}
	}
	let (Some(scene_path), Some(output_folder)) = (scene_path, output_folder) else {
		return Err(String::from(USAGE));
	};
	let start_time = Instant::now();
	let report = |text: &str| {
		if !is_quiet {
			println!("[{:.1} 초] {}", start_time.elapsed().as_secs_f64(), text);
		}
	};
	let json_text = std::fs::read_to_string(&scene_path).map_err(|error| format!("{} 을 읽지 못했다. ({})", scene_path.display(), error))?;
	let scene_folder = scene_path.parent().map_or(PathBuf::from("."), |folder| folder.to_path_buf());
	let mut scene = BakeScene::read(&json_text, &scene_folder)?;
	scene.settings.sample_count = sample_count.unwrap_or(scene.settings.sample_count);
	scene.settings.bounce_count = bounce_count.unwrap_or(scene.settings.bounce_count);
	report(&format!("장면: 모형 {} 개, 물체 {} 개, 빛 {} 개, 스레드 {} 개", scene.mesh_list.len(), scene.object_list.len(), scene.light_list.len(), thread_count));
	let result = bake_scene(&mut scene, thread_count, &report);
	for message in &result.message_list {
		report(message);
	}
	let name_list = write_result(&scene, &result, &scene_folder, &output_folder)?;
	if let Some(points_path) = points_path {
		report("자리마다의 답 재기");
		write_points(&scene, &points_path, &output_folder, thread_count)?;
	}
	report(&format!("{} 에 파일 {} 개를 썼다. (구운 텍셀 {} 개)", output_folder.display(), name_list.len(), result.texel_count));
	Ok(())
}

//==============================================================================
/// 시작.
//==============================================================================
fn main() -> ExitCode {
	match run() {
		Ok(()) => {
			ExitCode::SUCCESS
		}
		Err(error_message) => {
			eprintln!("{}", error_message);
			ExitCode::FAILURE
		}
	}
}
