//==============================================================================
//! 환경광, 환경 반사, 배경 하늘의 시험. (원본 tests/graphics3d/environmentlight.test.mjs 와 environmentlightchrome.test.mjs 와 같은 장면, 같은 기준)
//! - 앞쪽은 GL 없는 셈이다. 래디언스 .hdr 풀기(손으로 지은 바이트), 구면 조화 함수 투영(답을 식으로 아는 환경), 절차 하늘, LightEnvironment 의 환경 값.
//! - 뒤쪽은 128 x 128 의 RGBA16F 판에 HDR 출력(선형 값 그대로)으로 그린다. 공은 반지름 1 이고 카메라는 +z 에서 -z 를 보는 직교(반 너비 1.2)라 화소의 노멀이 (x, y, sqrt(1 - x^2 - y^2)), 시선이 (0, 0, 1) 이다.
//!   환경은 코드로 지은 정거 원통 .hdr 그림이나 절차 하늘이다. 해와 하늘과 땅 반구는 0 으로 두고 환경만 본다.
//! - 1. 흰 환경(furnace): 흰 금속과 흰 비금속 x 거칠기 다섯의 공이 환경과 같은 밝기다. (0.99 ~ 1.01, 가장자리 반지름 0.95 까지)
//! - 2. 툰의 환경 바탕빛: 축마다 변하는 환경에서 화소마다 식의 답(1 + a / 3)과 같다. 고르지 않으면 반구 그대로다.
//! - 3. Lit 의 환경 간접광: 화소마다 CPU 가 셈한 것(확산, 거칠기마다 GGX 로 모은 반사, 여러 번 튕김)과 견준다. 거칠기 0 은 환경의 반사 방향 색이다. 반사를 끈 길, 반구와 반사를 섞은 길, 돌림과 노출과 반사 세기, 빛 꼴 ÷π 도 같은 셈이다.
//! - 4. 배경 하늘: 카메라 여섯 벌(앞, 옆, 위, 아래, 기울임, 직교)의 화소가 그 광선 방향의 환경 색이다. 여섯 장의 큐브는 면마다의 색과 앞면과 옆면의 귀퉁이가 바로 보인다. 흐림 1 은 거칠기 1 로 모은 색이다.
//! - 5. 절차 하늘: 배경의 가장 밝은 화소가 해 자리이고(환경을 돌려도), 화소가 CPU 의 하늘 색과 같다. 거울 공은 해 원반을 뺀 하늘을 비춘다.
//! - 6. 그리기 줄: 하늘은 불투명한 상자에 가리고 비치는 판 뒤에 섞이며, 카메라 상대 렌더링에서 먼 자리도 원점과 같은 하늘이다.
//! - 7. 켜지 않은 장면: 환경맵을 걸었다 뺀 장면이 걸기 전과 비트까지 같고, 고르지 않은 툰은 환경맵을 건 동안에도 비트까지 같다.
//! - 8. 나눠 짓기, 품질 단계(낮음은 반사를 짓지 않음, 단계를 올리면 큐브를 다시 지음), 보통 그림과 여섯 장의 바탕빛, 샘플러 한도, 미리 짓기, 스킨 모형.
//! - Engine::new 가 지은 숨긴 창의 GL 컨텍스트(창을 띄우지 않는다)에서 그린다. GL 컨텍스트를 짓지 못하면 실패한다.
//! - 실행: cargo test --test environmentlight
//==============================================================================
use std::collections::HashMap;
use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};
use std::rc::Rc;
use vanilla::{create_box_geometry, create_sphere_geometry, DrawQueue3D, Engine, EngineConfiguration, EnvironmentMap, EnvironmentMapOptions, GlContext, HdrImage, IndirectMode, IndirectSource, LightEnvironment, LitMaterial, LitMaterialOptions, Matrix4, MeshBuilder, ProceduralSky, QualityItem, QualityLevel, SkinnedModel, SkinnedModelRenderer, SphericalHarmonics, ToonDrawOptions, ToonLightModel, ToonMesh, ToonPartOptions, ToonRenderer, ToonTextureOptions, UnlitMaterial, UnlitMaterialOptions, Vector3};

const SIZE: usize = 128;

/// 화면 화소와 그 색.
type SampleList = Vec<([f64; 3], [f64; 3])>;

//==============================================================================
/// 단위 벡터로.
//==============================================================================
fn normalize(vector: [f64; 3]) -> [f64; 3] {
	let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
	vector.map(|value| value / length)
}

//==============================================================================
/// 외적.
//==============================================================================
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
	[a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

//==============================================================================
/// 내적.
//==============================================================================
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

//==============================================================================
/// 셋 다 허용 오차 안인지.
//==============================================================================
fn check_near(actual: [f64; 3], expected: [f64; 3], tolerance: f64, message: &str) {
	assert!((0..3).all(|index| (actual[index] - expected[index]).abs() <= tolerance), "시험 실패: {} ({:?} 기대 {:?})", message, actual, expected);
}

//==============================================================================
/// 머리글과 화소 바이트로 .hdr 파일 짓기.
//==============================================================================
fn create_hdr_bytes(resolution_line: &str, pixel_bytes: &[u8], format: &str) -> Vec<u8> {
	let mut bytes = format!("#?RADIANCE\n# made by hand\nFORMAT={}\nEXPOSURE=2.0\n\n{}\n", format, resolution_line).into_bytes();
	bytes.extend_from_slice(pixel_bytes);
	bytes
}

//==============================================================================
/// 방향마다의 색으로 정거 원통 .hdr 그림 짓기.
//==============================================================================
fn create_hdr(read_color: impl Fn([f64; 3]) -> [f64; 3], width: usize, height: usize) -> HdrImage {
	let mut data = Vec::with_capacity(width * height * 4);
	for row in 0..height {
		for column in 0..width {
			let polar = (row as f64 + 0.5) / height as f64 * PI;
			let azimuth = ((column as f64 + 0.5) / width as f64 - 0.5) * 2.0 * PI;
			let color = read_color([polar.sin() * azimuth.sin(), polar.cos(), -polar.sin() * azimuth.cos()]);
			data.extend([color[0] as f32, color[1] as f32, color[2] as f32, 1.0]);
		}
	}
	HdrImage::new(width as u32, height as u32, data).expect("HDR 그림")
}

//==============================================================================
/// GL 없는 셈의 시험. (래디언스 .hdr, 구면 조화 함수, 절차 하늘, 장면 빛의 값)
//==============================================================================
fn test_calculation() {
	const RGBE: &str = "32-bit_rle_rgbe";
	// 1. 래디언스 .hdr. (값은 가수 x 2^(지수 - 136))
	let flat_image = HdrImage::decode(&create_hdr_bytes("-Y 2 +X 2", &[128, 64, 32, 129, 255, 0, 1, 136, 10, 20, 30, 0, 200, 100, 50, 144], RGBE)).expect("압축하지 않은 줄");
	assert_eq!((flat_image.get_width(), flat_image.get_height()), (2, 2), "시험 실패: 크기");
	assert_eq!(flat_image.get_data(), &[1.0, 0.5, 0.25, 1.0, 255.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 51200.0, 25600.0, 12800.0, 1.0], "시험 실패: 압축하지 않은 줄");
	let bottom_up_image = HdrImage::decode(&create_hdr_bytes("+Y 2 +X 1", &[128, 0, 0, 129, 0, 128, 0, 129], RGBE)).expect("아래에서 위로 적은 줄");
	assert_eq!(bottom_up_image.get_data(), &[0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0], "시험 실패: 아래에서 위로 적은 줄");
	let old_run_image = HdrImage::decode(&create_hdr_bytes("-Y 1 +X 5", &[128, 0, 64, 129, 1, 1, 1, 3, 0, 0, 128, 130], RGBE)).expect("옛 되풀이 압축");
	assert_eq!(old_run_image.get_data(), [[1.0f32, 0.0, 0.5, 1.0].repeat(4), vec![0.0, 0.0, 2.0, 1.0]].concat(), "시험 실패: 옛 되풀이 압축");
	// 너비 10: 빨강은 128 이 열 번, 초록은 0 ~ 9 그대로, 파랑은 7 이 네 번과 0 이 여섯 번, 지수는 136 이 열 번.
	let packed_image = HdrImage::decode(&create_hdr_bytes("-Y 1 +X 10", &[2, 2, 0, 10, 138, 128, 10, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 132, 7, 134, 0, 138, 136], RGBE)).expect("새 되풀이 압축");
	for column in 0..10 {
		assert_eq!(packed_image.get_data()[column * 4..column * 4 + 4], [128.0, column as f32, if column < 4 { 7.0 } else { 0.0 }, 1.0], "시험 실패: 새 되풀이 압축 {}", column);
	}
	assert!(HdrImage::decode(&[1, 2, 3, 10]).is_err(), "시험 실패: 머리글이 아닌 것");
	assert!(HdrImage::decode(&create_hdr_bytes("-Y 1 +X 1", &[1, 2, 3, 4], "32-bit_rle_xyze")).is_err(), "시험 실패: XYZ 색 파일");
	assert!(HdrImage::decode(&create_hdr_bytes("-Y 2 +X 2", &[1, 2, 3, 4], RGBE)).is_err(), "시험 실패: 끊긴 화소");
	assert!(HdrImage::decode(&create_hdr_bytes("-Y 1 +X 10", &[2, 2, 0, 10, 139, 128], RGBE)).is_err(), "시험 실패: 넘치는 되풀이");
	assert!(HdrImage::decode(&create_hdr_bytes("+X 1 -Y 1", &[1, 2, 3, 4], RGBE)).is_err(), "시험 실패: 돌린 그림");

	// 2. 구면 조화 함수. (확산 빛 ÷π 의 답: 상수 c 는 c, a + b y 는 a + 2/3 b y, x^2 은 1/3 + (x^2 - 1/3) / 4)
	type ReadColor = fn([f64; 3]) -> [f64; 3];
	let case_list: [(&str, ReadColor, ReadColor, f64); 3] = [
		("한 색", |_| [0.5, 1.0, 3.0], |_| [0.5, 1.0, 3.0], 0.003),
		("축마다 변하는 색", |direction| direction.map(|value| 1.0 + 0.5 * value), |direction| direction.map(|value| 1.0 + value / 3.0), 0.002),
		("이차로 변하는 색", |[x, y, z]| [x * x, x * y + 1.0, z * z], |[x, y, z]| [1.0 / 3.0 + (x * x - 1.0 / 3.0) / 4.0, x * y / 4.0 + 1.0, 1.0 / 3.0 + (z * z - 1.0 / 3.0) / 4.0], 0.003),
	];
	for (name, read_color, read_expected, tolerance) in case_list {
		let plane_image = create_hdr(read_color, 64, 32);
		let cube_size = 16;
		let face_direction_list: [fn(f64, f64) -> [f64; 3]; 6] = [|s, t| [1.0, -t, -s], |s, t| [-1.0, -t, s], |s, t| [s, 1.0, t], |s, t| [s, -1.0, -t], |s, t| [s, -t, 1.0], |s, t| [-s, -t, -1.0]];
		let face_data_list: Vec<Vec<f32>> = face_direction_list
			.iter()
			.map(|read_direction| {
				let mut data = Vec::new();
				for row in 0..cube_size {
					for column in 0..cube_size {
						let color = read_color(normalize(read_direction(2.0 * (column as f64 + 0.5) / cube_size as f64 - 1.0, 2.0 * (row as f64 + 0.5) / cube_size as f64 - 1.0)));
						data.extend([color[0] as f32, color[1] as f32, color[2] as f32, 1.0]);
					}
				}
				data
			})
			.collect();
		let harmonics_list = [("함수", SphericalHarmonics::create_from_function(read_color, 64, 32)), ("정거 원통", SphericalHarmonics::create_from_equirectangular(plane_image.get_data(), 64, 32)), ("큐브", SphericalHarmonics::create_from_cube_faces(&face_data_list, cube_size))];
		for (path, harmonics) in harmonics_list {
			let vectors = harmonics.read_irradiance_vectors(2.0);
			for direction in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.6, 0.0, -0.8], [-0.48, 0.6, 0.64]] {
				check_near(harmonics.read_irradiance(direction), read_expected(direction), tolerance, &format!("{} {} 확산 {:?}", name, path, direction));
				check_near(harmonics.read_radiance(direction), read_color(direction), tolerance * 3.0, &format!("{} {} 되살림 {:?}", name, path, direction));
				let [x, y, z] = direction;
				let basis_list = [1.0, y, z, x, x * y, y * z, 3.0 * z * z - 1.0, x * z, x * x - y * y];
				let shader_color = std::array::from_fn(|channel| basis_list.iter().enumerate().map(|(index, basis)| vectors[index * 4 + channel] as f64 * basis).sum::<f64>() / 2.0);
				check_near(shader_color, harmonics.read_irradiance(direction), 0.00001, &format!("{} {} 셰이더 벡터 {:?}", name, path, direction));
			}
		}
	}

	// 3. 절차 하늘.
	let mut sky = ProceduralSky::new();
	assert!(sky.is_sun_following(), "시험 실패: 처음에는 장면 빛의 해를 따른다");
	sky.set_sun_direction([0.0, -1.0, 1.0]);
	assert!(!sky.is_sun_following(), "시험 실패: 해 방향을 정하면 따르지 않는다");
	let to_sun = [0.0, FRAC_1_SQRT_2, -FRAC_1_SQRT_2];
	assert!(sky.read_radiance(to_sun, true)[0] > 15.0 && sky.read_radiance(to_sun, false)[0] < 1.5, "시험 실패: 해 원반은 달라고 할 때만");
	assert!(sky.read_radiance([0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2], true)[0] < 0.3, "시험 실패: 해 반대쪽에는 원반이 없다");
	check_near(sky.read_radiance([0.0, -1.0, 0.0], false), sky.get_ground_color(), 0.0001, "지평선 아래는 땅 색");
	check_near(sky.read_radiance([1.0, 0.0, 0.0], false), [0.55, 0.7, 0.86], 0.01, "낮의 지평선 색");
	let sky_version = sky.get_version();
	sky.set_sun_direction([0.0, -0.05, 1.0]);
	assert!(sky.get_version() > sky_version, "시험 실패: 해를 옮기면 판 번호가 오른다");
	let sunset_color = sky.read_radiance([0.0, 0.0, -1.0], false);
	assert!(sunset_color[0] > sunset_color[2] * 2.0, "시험 실패: 해가 낮으면 해 쪽 지평선이 노을 색 {:?}", sunset_color);
	let away_color = sky.read_radiance([0.0, 0.0, 1.0], false);
	assert!(away_color[0] / away_color[2] < sunset_color[0] / sunset_color[2] * 0.6, "시험 실패: 해 반대쪽은 덜 물든다 {:?}", away_color);
	sky.set_sun_direction([0.0, 0.5, 1.0]);
	assert!(sky.read_radiance([0.0, 1.0, 0.0], false)[2] < 0.02, "시험 실패: 해가 지면 어둡다");
	let same_version = sky.get_version();
	sky.set_sun_direction([0.0, 0.5, 1.0]);
	assert_eq!(sky.get_version(), same_version, "시험 실패: 같은 해 방향은 판 번호를 올리지 않는다");

	// 4. 장면 빛의 환경 값.
	let mut light_environment = LightEnvironment::new();
	assert!(light_environment.get_environment_map().is_none() && !light_environment.is_sky_visible(), "시험 실패: 처음에는 환경맵도 하늘도 없다");
	let light_version = light_environment.get_version();
	let environment_version = light_environment.get_environment_version();
	light_environment.set_environment_rotation(1.5);
	light_environment.set_environment_exposure(-1.0);
	light_environment.set_reflection_intensity(0.5);
	assert_eq!(light_environment.get_version(), light_version, "시험 실패: 환경 값은 빛 판 번호를 올리지 않는다");
	assert_eq!(light_environment.get_environment_version(), environment_version + 3, "시험 실패: 환경 판 번호");
	assert_eq!(light_environment.get_environment_exposure(), 0.0, "시험 실패: 노출은 0 아래로 내려가지 않는다");
	light_environment.set_sky_blur(3.0);
	assert_eq!(light_environment.get_sky_blur(), 1.0, "시험 실패: 흐림은 1 까지");
	light_environment.set_indirect_mode(IndirectMode::Lightmap);
	assert_eq!(light_environment.get_indirect_mode(), IndirectMode::SphericalHarmonics, "시험 실패: 갖추지 않은 길은 무시한다");
	assert!(light_environment.is_quality_following(QualityItem::EnvironmentReflection), "시험 실패: 처음에는 품질을 따른다");
	light_environment.set_reflection_enabled(false);
	assert!(!light_environment.is_quality_following(QualityItem::EnvironmentReflection), "시험 실패: 직접 정하면 따르지 않는다");
}

//==============================================================================
/// GGX 로 모은 선형 환경의 줄어드는 몫. (V = N = R 로 보고 노멀 쪽 코사인을 곱해 모으면 1 + a d 의 a 에 이 몫이 곱해진다)
//==============================================================================
fn read_filtered_share(roughness: f64) -> f64 {
	let alpha = roughness * roughness;
	const COUNT: usize = 100000;
	let (mut sum, mut weight_sum) = (0.0, 0.0);
	for index in 0..COUNT {
		let amount = (index as f64 + 0.5) / COUNT as f64;
		let light_cosine = 2.0 * (1.0 - amount) / (1.0 + (alpha * alpha - 1.0) * amount) - 1.0;
		if light_cosine > 0.0 {
			sum += light_cosine * light_cosine;
			weight_sum += light_cosine;
		}
	}
	sum / weight_sum
}

//==============================================================================
/// 환경 BRDF 의 수치 적분. (GGX, Smith k = alpha / 2, Schlick, litshader.rs 의 직접 빛과 같은 식, [F0 크기, 치우침])
//==============================================================================
fn integrate_brdf(roughness: f64, normal_dot_view: f64) -> [f64; 2] {
	let alpha = roughness * roughness;
	const COUNT: u32 = 2048;
	let geometry_k = alpha / 2.0;
	let view_sine = (1.0 - normal_dot_view * normal_dot_view).max(0.0).sqrt();
	let (mut scale, mut bias) = (0.0, 0.0);
	for index in 0..COUNT {
		let first = (index as f64 + 0.5) / COUNT as f64;
		let second = index.reverse_bits() as f64 / 4294967296.0;
		let cosine = ((1.0 - first) / (1.0 + (alpha * alpha - 1.0) * first)).sqrt();
		let sine = (1.0 - cosine * cosine).sqrt();
		let view_dot_half = view_sine * sine * (2.0 * PI * second).cos() + normal_dot_view * cosine;
		let light_cosine = 2.0 * view_dot_half * cosine - normal_dot_view;
		if light_cosine <= 0.0 || view_dot_half <= 0.0 {
			continue;
		}
		let geometry = light_cosine / (light_cosine * (1.0 - geometry_k) + geometry_k) * normal_dot_view / (normal_dot_view * (1.0 - geometry_k) + geometry_k);
		let visibility = geometry * view_dot_half / (cosine * normal_dot_view);
		let fresnel = (1.0 - view_dot_half).powi(5);
		scale += (1.0 - fresnel) * visibility;
		bias += fresnel * visibility;
	}
	[scale / COUNT as f64, bias / COUNT as f64]
}

/// Lit 의 환경 간접광 한 벌의 설정.
#[derive(Clone, Copy)]
struct LitSetup {
	name: &'static str,
	metallic: f64,
	roughness: f64,
	rotation: f64,
	exposure: f64,
	reflection_intensity: f64,
	is_reflection_enabled: bool,
	is_hemisphere: bool,
	is_material_hemisphere: bool,
	is_energy_normalized: bool,
}

const LIT_BASE_COLOR: [f64; 3] = [0.9, 0.5, 0.2];
const MIXED_SETUP: LitSetup = LitSetup { name: "처음 값", metallic: 0.5, roughness: 0.4, rotation: 0.0, exposure: 1.0, reflection_intensity: 1.0, is_reflection_enabled: true, is_hemisphere: false, is_material_hemisphere: false, is_energy_normalized: false };

//==============================================================================
/// Lit 의 환경 간접광 셈. (환경의 색은 축마다 1 + 0.5 a, 확산은 1 + a / 3)
//==============================================================================
fn evaluate_environment(setup: &LitSetup, filtered_share_table: &mut HashMap<u64, f64>, normal: [f64; 3]) -> [f64; 3] {
	let roughness = setup.roughness.max(0.045);
	let filtered_share = *filtered_share_table.entry(roughness.to_bits()).or_insert_with(|| if setup.roughness < 0.045 { 1.0 } else { read_filtered_share(roughness) });
	let rotate = |[x, y, z]: [f64; 3]| [x * setup.rotation.cos() - z * setup.rotation.sin(), y, x * setup.rotation.sin() + z * setup.rotation.cos()];
	let reflection = rotate([2.0 * normal[2] * normal[0], 2.0 * normal[2] * normal[1], 2.0 * normal[2] * normal[2] - 1.0]);
	let irradiance = rotate(normal).map(|value| (1.0 + value / 3.0) * setup.exposure);
	let hemisphere = 0.25 * if setup.is_energy_normalized { 1.0 / PI } else { 1.0 };
	let diffuse_light = if setup.is_hemisphere || setup.is_material_hemisphere { [hemisphere; 3] } else { irradiance };
	let radiance = reflection.map(|value| (if setup.is_reflection_enabled { 1.0 + 0.5 * filtered_share * value } else { 1.0 + value / 3.0 }) * setup.exposure * setup.reflection_intensity);
	let [scale, bias] = integrate_brdf(roughness, normal[2]);
	let lost = 1.0 - (scale + bias).min(1.0);
	let share_list = LIT_BASE_COLOR.map(|channel| {
		let fresnel_base = 0.04 * (1.0 - setup.metallic) + channel * setup.metallic;
		let single = fresnel_base * scale + bias;
		let average = fresnel_base + (1.0 - fresnel_base) / 21.0;
		(single, single * average * lost / (1.0 - average * lost))
	});
	let diffuse_share = (1.0 - setup.metallic) * (1.0 - share_list.iter().map(|(single, multiple)| single + multiple).fold(0.0, f64::max));
	std::array::from_fn(|index| LIT_BASE_COLOR[index] * diffuse_light[index] * diffuse_share + radiance[index] * share_list[index].0 + diffuse_light[index] * share_list[index].1)
}

//==============================================================================
/// 화소 목록이 기준에 닿는지. (상대 차이 tolerance 나 절대 차이 minimum_difference 안, 가장 큰 상대 차이를 돌려준다)
//==============================================================================
fn check_samples(sample_list: &SampleList, mut read_expected: impl FnMut([f64; 3]) -> [f64; 3], tolerance: f64, minimum_difference: f64, message: &str) -> f64 {
	let mut maximum_error = 0.0f64;
	for (direction, color) in sample_list {
		let expected = read_expected(*direction);
		for channel in 0..3 {
			let difference = (color[channel] - expected[channel]).abs();
			maximum_error = maximum_error.max(difference / expected[channel].max(0.05));
			assert!(difference <= (expected[channel] * tolerance).max(minimum_difference), "시험 실패: {} ({:?} 기대 {:?}, 자리 {:?})", message, color, expected, direction);
		}
	}
	maximum_error
}

/// 그릴 판.
struct Target<'a> {
	gl: &'a GlContext,
	framebuffer: glow::Framebuffer,
	sphere_view_matrix: Matrix4,
	sphere_projection_matrix: Matrix4,
	sky_projection_matrix: Matrix4,
}

impl Target<'_> {
	//==============================================================================
	/// 판을 묶고 검정으로 비우기.
	//==============================================================================
	fn bind(&self) {
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.viewport(0, 0, SIZE as i32, SIZE as i32);
			self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
			self.gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
		}
	}

	//==============================================================================
	/// 화소 읽기. (RGBA 실수)
	//==============================================================================
	fn read(&self) -> Vec<f32> {
		let mut bytes = vec![0u8; SIZE * SIZE * 16];
		unsafe {
			self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
			self.gl.read_pixels(0, 0, SIZE as i32, SIZE as i32, glow::RGBA, glow::FLOAT, glow::PixelPackData::Slice(Some(&mut bytes)));
		}
		bytes.chunks_exact(4).map(|chunk| f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect()
	}

	//==============================================================================
	/// 공 하나 그리고 읽기.
	//==============================================================================
	fn draw_sphere(&self, renderer: &mut ToonRenderer, mesh: &ToonMesh, options: ToonDrawOptions) -> Vec<f32> {
		self.bind();
		renderer.begin_frame_with_matrices(self.gl, &self.sphere_view_matrix, &self.sphere_projection_matrix);
		renderer.draw_mesh(self.gl, mesh, &Matrix4::create_identity(), options);
		renderer.end_frame(self.gl);
		self.read()
	}

	//==============================================================================
	/// 배경 하늘만 그리고 읽기.
	//==============================================================================
	fn draw_sky(&self, renderer: &mut ToonRenderer, eye: [f64; 3], forward: [f64; 3], up: [f64; 3], is_orthographic: bool) -> Vec<f32> {
		let view_matrix = Matrix4::create_look_at(Vector3::create(eye[0], eye[1], eye[2]), Vector3::create(eye[0] + forward[0], eye[1] + forward[1], eye[2] + forward[2]), Vector3::create(up[0], up[1], up[2]));
		self.bind();
		renderer.begin_frame_with_matrices(self.gl, &view_matrix, if is_orthographic { &self.sphere_projection_matrix } else { &self.sky_projection_matrix });
		renderer.draw_sky(self.gl);
		renderer.end_frame(self.gl);
		self.read()
	}

	//==============================================================================
	/// 그리기 줄 그리고 읽기.
	//==============================================================================
	fn draw_queue(&self, renderer: &mut ToonRenderer, queue: &DrawQueue3D, view_matrix: &Matrix4, projection_matrix: &Matrix4) -> Vec<f32> {
		self.bind();
		queue.draw_with_matrices(self.gl, renderer, view_matrix, projection_matrix);
		self.read()
	}
}

//==============================================================================
/// 화소 하나.
//==============================================================================
fn read_pixel(pixels: &[f32], column: usize, row: usize) -> [f64; 3] {
	let offset = (row * SIZE + column) * 4;
	[pixels[offset] as f64, pixels[offset + 1] as f64, pixels[offset + 2] as f64]
}

//==============================================================================
/// 공의 화소 자리(격자, 가장자리 반지름 0.9 안)마다 노멀과 색.
//==============================================================================
fn read_sphere_samples(pixels: &[f32]) -> SampleList {
	let mut sample_list = Vec::new();
	for row in [22, 36, 50, 64, 78, 92, 106] {
		for column in [22, 36, 50, 64, 78, 92, 106] {
			let x = ((column as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * 1.2;
			let y = ((row as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * 1.2;
			if x * x + y * y < 0.81 {
				sample_list.push(([x, y, (1.0 - x * x - y * y).sqrt()], read_pixel(pixels, column, row)));
			}
		}
	}
	sample_list
}

//==============================================================================
/// 화소의 광선 방향. (바라보는 쪽, 위)
//==============================================================================
fn read_ray(forward: [f64; 3], up: [f64; 3], (column, row): (usize, usize), is_orthographic: bool) -> [f64; 3] {
	let front = normalize(forward);
	let right = normalize(cross(front, up));
	let top = cross(right, front);
	let scale = if is_orthographic { 0.0 } else { (PI / 6.0).tan() };
	let horizontal = ((column as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * scale;
	let vertical = ((row as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * scale;
	normalize(std::array::from_fn(|axis| front[axis] + right[axis] * horizontal + top[axis] * vertical))
}

const SKY_POINT_LIST: [(usize, usize); 5] = [(64, 64), (4, 4), (123, 4), (4, 123), (100, 40)];

//==============================================================================
/// 네 귀퉁이의 색으로 16 x 16 면 짓기. (왼쪽 위, 오른쪽 위, 왼쪽 아래, 오른쪽 아래, 첫 줄이 맨 윗줄)
//==============================================================================
fn create_face(corner_list: [[u8; 3]; 4]) -> Vec<u8> {
	let mut data = Vec::new();
	for row in 0..16 {
		for column in 0..16 {
			let color = corner_list[usize::from(row >= 8) * 2 + usize::from(column >= 8)];
			data.extend([color[0], color[1], color[2], 255]);
		}
	}
	data
}

//==============================================================================
/// 장면 빛 고치기.
//==============================================================================
fn environment_mut(renderer: &mut ToonRenderer) -> &mut LightEnvironment {
	renderer.get_light_set_mut().get_light_environment_mut()
}

//==============================================================================
/// 툰 상자와 Lit 상자를 담은 줄.
//==============================================================================
fn build_mixed_queue<'a>(box_mesh: &'a ToonMesh, material: &'a LitMaterial) -> DrawQueue3D<'a> {
	let mut queue = DrawQueue3D::new();
	queue.add_mesh(box_mesh, &Matrix4::create_translation(-0.6, 0.0, 0.0), ToonDrawOptions { tint_color: [1.0, 0.8, 0.6, 1.0], ..ToonDrawOptions::default() });
	queue.add_mesh(box_mesh, &Matrix4::create_translation(0.6, 0.0, 0.0), ToonDrawOptions { mesh_material: Some(material), ..ToonDrawOptions::default() });
	queue
}

fn main() {
	test_calculation();
	let engine = Engine::new(EngineConfiguration::new());
	let graphic = engine.get_graphic().expect("GL 컨텍스트를 짓지 못함 (화면 서버)");
	let gl = graphic.get_gl();
	let framebuffer = unsafe {
		let color_texture = gl.create_texture().unwrap();
		gl.bind_texture(glow::TEXTURE_2D, Some(color_texture));
		gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA16F as i32, SIZE as i32, SIZE as i32, 0, glow::RGBA, glow::HALF_FLOAT, glow::PixelUnpackData::Slice(None));
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
		gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
		gl.bind_texture(glow::TEXTURE_2D, None);
		let depth_renderbuffer = gl.create_renderbuffer().unwrap();
		gl.bind_renderbuffer(glow::RENDERBUFFER, Some(depth_renderbuffer));
		gl.renderbuffer_storage(glow::RENDERBUFFER, glow::DEPTH_COMPONENT24, SIZE as i32, SIZE as i32);
		gl.bind_renderbuffer(glow::RENDERBUFFER, None);
		let framebuffer = gl.create_framebuffer().unwrap();
		gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
		gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color_texture), 0);
		gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::RENDERBUFFER, Some(depth_renderbuffer));
		assert_eq!(gl.check_framebuffer_status(glow::FRAMEBUFFER), glow::FRAMEBUFFER_COMPLETE, "시험 실패: 프레임버퍼를 짓지 못함");
		framebuffer
	};
	let target = Target {
		gl,
		framebuffer,
		sphere_view_matrix: Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)),
		sphere_projection_matrix: Matrix4::create_orthographic(-1.2, 1.2, -1.2, 1.2, 0.1, 20.0),
		sky_projection_matrix: Matrix4::create_perspective(PI / 3.0, 1.0, 0.1, 50.0),
	};
	let mut renderer = ToonRenderer::new(gl).expect("툰 렌더러");
	renderer.set_hdr_output(true);
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);
	let part_options = ToonPartOptions { has_outline: false, ..ToonPartOptions::default() };
	let mut sphere_builder = MeshBuilder::new();
	sphere_builder.add_part(&create_sphere_geometry(1.0, 128, 96, PI), &Matrix4::create_identity(), "#ffffff", part_options);
	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).expect("공 모형");
	let mut box_builder = MeshBuilder::new();
	box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#ffffff", part_options);
	let box_mesh = renderer.create_mesh(gl, &box_builder.read_arrays()).expect("상자 모형");
	let default_options = EnvironmentMapOptions::default();
	let small_options = EnvironmentMapOptions { resolution: 32, ..EnvironmentMapOptions::default() };

	// 1. 흰 환경.
	let furnace_color = [0.5, 1.0, 2.0];
	let furnace_map = EnvironmentMap::create_from_hdr_image(gl, &create_hdr(|_| furnace_color, 32, 16), default_options).expect("흰 환경");
	environment_mut(&mut renderer).set_environment_map(Some(&furnace_map));
	for metallic in [0.0, 1.0] {
		for roughness in [0.0, 0.25, 0.5, 0.75, 1.0] {
			let material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: metallic, roughness_factor: roughness, ..LitMaterialOptions::default() });
			let pixels = target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() });
			let (mut minimum, mut maximum) = (f64::INFINITY, f64::NEG_INFINITY);
			for row in 0..SIZE {
				for column in 0..SIZE {
					let x = ((column as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * 1.2;
					let y = ((row as f64 + 0.5) / SIZE as f64 * 2.0 - 1.0) * 1.2;
					if x * x + y * y > 0.9025 {
						continue;
					}
					for (value, expected) in read_pixel(&pixels, column, row).iter().zip(furnace_color) {
						minimum = minimum.min(value / expected);
						maximum = maximum.max(value / expected);
					}
				}
			}
			println!("흰 환경 금속 {} 거칠기 {}: {:.4} ~ {:.4}", metallic, roughness, minimum, maximum);
			assert!(minimum > 0.99 && maximum < 1.01, "시험 실패: 흰 환경의 에너지 (금속 {}, 거칠기 {}, {} ~ {})", metallic, roughness, minimum, maximum);
		}
	}

	// 2. 툰의 환경 바탕빛. (환경의 색은 축마다 1 + 0.5 a)
	let axis_map = EnvironmentMap::create_from_hdr_image(gl, &create_hdr(|direction| direction.map(|value| 1.0 + 0.5 * value), 256, 128), default_options).expect("축마다 변하는 환경");
	environment_mut(&mut renderer).set_environment_map(Some(&axis_map));
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.25; 3], [0.25; 3]);
	let toon_plain = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions::default()));
	check_samples(&toon_plain, |_| [0.25; 3], 0.005, 0.003, "고르지 않은 툰은 반구");
	let read_axis_irradiance = |normal: [f64; 3]| normal.map(|value| 1.0 + value / 3.0);
	renderer.get_light_set_mut().get_light_response_mut().set_environment_diffuse(true);
	target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions::default());
	let toon_environment = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions::default()));
	println!("툰 환경 바탕빛의 가장 큰 차이 {:.4}", check_samples(&toon_environment, read_axis_irradiance, 0.01, 0.003, "툰의 환경 바탕빛"));
	let light_model = renderer.get_light_set().get_light_response().get_light_model();
	renderer.set_light_model(ToonLightModel { is_energy_normalized: true, ..light_model });
	let toon_energy_normalized = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions::default()));
	check_samples(&toon_energy_normalized, read_axis_irradiance, 0.01, 0.003, "툰의 환경 바탕빛 (빛 꼴 ÷π)");
	renderer.set_light_model(light_model);
	renderer.get_light_set_mut().get_light_response_mut().set_environment_diffuse(false);

	// 3. Lit 의 환경 간접광.
	let mut setup_list = Vec::new();
	for metallic in [0.0, 1.0] {
		for roughness in [0.0, 0.3, 0.6, 1.0] {
			setup_list.push(LitSetup { name: "금속과 거칠기", metallic, roughness, ..MIXED_SETUP });
		}
	}
	setup_list.push(LitSetup { name: "반사 끔", is_reflection_enabled: false, reflection_intensity: 0.7, ..MIXED_SETUP });
	setup_list.push(LitSetup { name: "반구와 반사", is_hemisphere: true, ..MIXED_SETUP });
	setup_list.push(LitSetup { name: "재질이 고른 반구", is_material_hemisphere: true, ..MIXED_SETUP });
	setup_list.push(LitSetup { name: "반구와 반사 ÷π", is_hemisphere: true, is_energy_normalized: true, ..MIXED_SETUP });
	setup_list.push(LitSetup { name: "돌림", rotation: FRAC_PI_2, ..MIXED_SETUP });
	setup_list.push(LitSetup { name: "돌림과 노출과 세기", rotation: -0.6, exposure: 1.7, reflection_intensity: 0.4, ..MIXED_SETUP });
	setup_list.push(LitSetup { name: "빛 꼴 ÷π", is_energy_normalized: true, ..MIXED_SETUP });
	setup_list.push(MIXED_SETUP);
	let mut filtered_share_table = HashMap::new();
	for setup in setup_list.iter() {
		let light_environment = environment_mut(&mut renderer);
		light_environment.set_environment_rotation(setup.rotation);
		light_environment.set_environment_exposure(setup.exposure);
		light_environment.set_reflection_intensity(setup.reflection_intensity);
		light_environment.set_reflection_enabled(setup.is_reflection_enabled);
		light_environment.set_indirect_mode(if setup.is_hemisphere { IndirectMode::Hemisphere } else { IndirectMode::SphericalHarmonics });
		renderer.set_light_model(ToonLightModel { is_energy_normalized: setup.is_energy_normalized, ..light_model });
		let material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: LIT_BASE_COLOR, metallic_factor: setup.metallic, roughness_factor: setup.roughness, ..LitMaterialOptions::default() });
		if setup.is_material_hemisphere {
			material.get_material_base().set_receives_indirect(IndirectSource::Hemisphere);
		}
		let sample_list = read_sphere_samples(&target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions { mesh_material: Some(&material), ..ToonDrawOptions::default() }));
		// 근사식의 치우침 오차가 0.006 이라 어두운 채널은 절대 차이로 본다.
		let maximum_error = check_samples(&sample_list, |normal| evaluate_environment(setup, &mut filtered_share_table, normal), 0.03, 0.008, &format!("Lit 환경 {} (금속 {}, 거칠기 {})", setup.name, setup.metallic, setup.roughness));
		println!("Lit 환경 {} (금속 {}, 거칠기 {}): 가장 큰 차이 {:.4}", setup.name, setup.metallic, setup.roughness, maximum_error);
	}
	renderer.set_light([0.0, 0.0, -1.0], [0.0; 3], [0.0; 3], [0.0; 3]);

	// 4. 배경 하늘.
	environment_mut(&mut renderer).set_sky_visible(true);
	let eye = [3.0, -2.0, 7.0];
	let read_sky_samples = |renderer: &mut ToonRenderer, forward: [f64; 3], up: [f64; 3], is_orthographic: bool| -> SampleList {
		let pixels = target.draw_sky(renderer, eye, forward, up, is_orthographic);
		SKY_POINT_LIST.iter().map(|point| (read_ray(forward, up, *point, is_orthographic), read_pixel(&pixels, point.0, point.1))).collect()
	};
	for (name, forward, up, is_orthographic) in [
		("앞", [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], false),
		("오른쪽", [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], false),
		("위", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], false),
		("아래", [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], false),
		("기울임", [-0.6, 0.3, 0.8], [0.4, 1.0, 0.1], false),
		("직교", [-0.6, 0.3, 0.8], [0.0, 1.0, 0.0], true),
	] {
		check_samples(&read_sky_samples(&mut renderer, forward, up, is_orthographic), |direction| direction.map(|value| 1.0 + 0.5 * value), 0.01, 0.003, &format!("하늘 {}", name));
	}
	environment_mut(&mut renderer).set_environment_rotation(0.8);
	environment_mut(&mut renderer).set_environment_exposure(1.5);
	let (tilted_forward, upward) = ([0.5, 0.2, -1.0], [0.0, 1.0, 0.0]);
	let (rotation_sine, rotation_cosine) = 0.8f64.sin_cos();
	check_samples(&read_sky_samples(&mut renderer, tilted_forward, upward, false), |[x, y, z]| [x * rotation_cosine - z * rotation_sine, y, x * rotation_sine + z * rotation_cosine].map(|value| (1.0 + 0.5 * value) * 1.5), 0.01, 0.003, "돌리고 노출을 건 하늘");
	environment_mut(&mut renderer).set_environment_rotation(0.0);
	environment_mut(&mut renderer).set_environment_exposure(1.0);
	environment_mut(&mut renderer).set_sky_blur(1.0);
	let rough_share = read_filtered_share(1.0);
	check_samples(&read_sky_samples(&mut renderer, tilted_forward, upward, false), |direction| direction.map(|value| 1.0 + 0.5 * rough_share * value), 0.04, 0.003, "흐린 하늘");
	environment_mut(&mut renderer).set_sky_blur(0.0);
	const RED: [u8; 3] = [255, 0, 0];
	const GREEN: [u8; 3] = [0, 255, 0];
	const BLUE: [u8; 3] = [0, 0, 255];
	const WHITE: [u8; 3] = [255, 255, 255];
	let face_list = [create_face([BLUE, RED, WHITE, GREEN]), create_face([[255, 255, 0]; 4]), create_face([RED, RED, GREEN, GREEN]), create_face([[255, 0, 255]; 4]), create_face([RED, GREEN, BLUE, WHITE]), create_face([[0, 255, 255]; 4])];
	let cube_map = EnvironmentMap::create_from_cube_images(gl, 16, &[&face_list[0], &face_list[1], &face_list[2], &face_list[3], &face_list[4], &face_list[5]], small_options).expect("여섯 장의 환경");
	environment_mut(&mut renderer).set_environment_map(Some(&cube_map));
	for (name, forward, up, corner_list) in [
		("앞", [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0]]),
		("오른쪽", [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 1.0, 0.0]]),
		("위", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [[1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 1.0, 0.0]]),
		("왼쪽", [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [[1.0, 1.0, 0.0]; 4]),
		("아래", [0.0, -1.0, 0.0], [0.0, 0.0, -1.0], [[1.0, 0.0, 1.0]; 4]),
		("뒤", [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [[0.0, 1.0, 1.0]; 4]),
	] {
		let pixels = target.draw_sky(&mut renderer, [0.0; 3], forward, up, false);
		for (index, (column, row)) in [(40, 88), (88, 88), (40, 40), (88, 40)].into_iter().enumerate() {
			check_near(read_pixel(&pixels, column, row), corner_list[index], 0.002, &format!("큐브 하늘 {} 귀퉁이 {}", name, index));
		}
	}
	let gray_face = create_face([[188; 3]; 4]);
	let gray_cube_map = EnvironmentMap::create_from_cube_images(gl, 16, &[&gray_face; 6].map(|face| face.as_slice()), small_options).expect("회색 큐브");
	let gray_image_map = EnvironmentMap::create_from_image(gl, 16, 16, &gray_face, small_options).expect("회색 그림");
	for gray_map in [&gray_cube_map, &gray_image_map] {
		gray_map.build(gl);
		check_near(gray_map.get_spherical_harmonics().expect("바탕빛").read_irradiance([0.6, 0.0, 0.8]), [0.5028865; 3], 0.003, "보통 그림은 sRGB 를 풀어 받는다");
	}
	cube_map.build(gl);
	let cube_harmonics = cube_map.get_spherical_harmonics().expect("바탕빛");
	let (left_color, back_color) = (cube_harmonics.read_irradiance([-1.0, 0.0, 0.0]), cube_harmonics.read_irradiance([0.0, 0.0, 1.0]));
	assert!(left_color[0] > left_color[2] + 0.2 && back_color[2] > back_color[0] + 0.2, "시험 실패: 여섯 장의 바탕빛 방향 {:?} {:?}", left_color, back_color);

	// 5. 절차 하늘.
	let sky_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), default_options).expect("하늘 환경");
	environment_mut(&mut renderer).set_environment_map(Some(&sky_map));
	let sun_direction = [0.35, -0.5, 0.8];
	let to_sun = normalize(sun_direction.map(|value: f64| -value));
	for rotation in [0.0f64, 1.1] {
		environment_mut(&mut renderer).set_environment_rotation(rotation);
		environment_mut(&mut renderer).set_sun_direction(sun_direction);
		let forward = [-0.1, 0.35, -0.9];
		let pixels = target.draw_sky(&mut renderer, [0.0; 3], forward, upward, false);
		let (mut brightest, mut sum_x, mut sum_y, mut count) = (0.0f64, 0.0, 0.0, 0.0);
		for row in 0..SIZE {
			for column in 0..SIZE {
				let value = read_pixel(&pixels, column, row)[0];
				brightest = brightest.max(value);
				if value > 10.0 {
					sum_x += column as f64 + 0.5;
					sum_y += row as f64 + 0.5;
					count += 1.0;
				}
			}
		}
		assert!(brightest > 15.0 && count >= 4.0, "시험 실패: 해 원반이 보인다 ({}, {})", brightest, count);
		let front = normalize(forward);
		let right = normalize(cross(front, upward));
		let top = cross(right, front);
		let screen_scale = dot(to_sun, front) * (PI / 6.0).tan();
		let expected_center = [(dot(to_sun, right) / screen_scale * 0.5 + 0.5) * SIZE as f64, (dot(to_sun, top) / screen_scale * 0.5 + 0.5) * SIZE as f64];
		assert!((sum_x / count - expected_center[0]).abs() < 1.0 && (sum_y / count - expected_center[1]).abs() < 1.0, "시험 실패: 해 자리 (돌림 {}, {:?} 기대 {:?})", rotation, [sum_x / count, sum_y / count], expected_center);
		let sample_list: SampleList = SKY_POINT_LIST.iter().chain(&[(30, 100), (110, 90)]).map(|point| (read_ray(forward, upward, *point, false), read_pixel(&pixels, point.0, point.1))).collect();
		let sky = sky_map.get_sky().expect("하늘");
		check_samples(&sample_list, |[x, y, z]| sky.read_radiance([x * rotation.cos() - z * rotation.sin(), y, x * rotation.sin() + z * rotation.cos()], true), 0.01, 0.003, &format!("절차 하늘 화소 (돌림 {})", rotation));
	}
	environment_mut(&mut renderer).set_environment_rotation(0.0);
	let mirror_material = LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, roughness_factor: 0.0, ..LitMaterialOptions::default() });
	let mirror_pixels = target.draw_sphere(&mut renderer, &sphere_mesh, ToonDrawOptions { mesh_material: Some(&mirror_material), ..ToonDrawOptions::default() });
	let mirror_sample_list: SampleList = read_sphere_samples(&mirror_pixels).into_iter().map(|(normal, color)| ([2.0 * normal[2] * normal[0], 2.0 * normal[2] * normal[1], 2.0 * normal[2] * normal[2] - 1.0], color)).filter(|(reflection, _)| reflection[1].abs() > 0.08).collect();
	assert!(mirror_sample_list.len() > 10, "시험 실패: 거울 공의 화소");
	let mirror_error = check_samples(&mirror_sample_list, |reflection| sky_map.get_sky().expect("하늘").read_radiance(reflection, false), 0.05, 0.003, "거울 공이 비춘 절차 하늘");
	println!("거울 공이 비춘 절차 하늘의 가장 큰 차이 {:.4}", mirror_error);

	// 6. 그리기 줄과 카메라 상대 렌더링.
	environment_mut(&mut renderer).set_environment_map(Some(&axis_map));
	let opaque_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.1, 0.2, 0.3], ..UnlitMaterialOptions::default() });
	let glass_material = UnlitMaterial::new(UnlitMaterialOptions { base_color_factor: [0.0; 3], opacity: 0.25, ..UnlitMaterialOptions::default() });
	let draw_queue_at = |renderer: &mut ToonRenderer, eye: [f64; 3]| {
		let mut queue = DrawQueue3D::new();
		queue.add_mesh(&box_mesh, &Matrix4::create_translation(eye[0] - 1.0, eye[1], eye[2] - 4.0), ToonDrawOptions { mesh_material: Some(&opaque_material), ..ToonDrawOptions::default() });
		queue.add_mesh(&box_mesh, &Matrix4::create_translation(eye[0] + 1.0, eye[1], eye[2] - 4.0), ToonDrawOptions { mesh_material: Some(&glass_material), ..ToonDrawOptions::default() });
		let view_matrix = Matrix4::create_look_at(Vector3::create(eye[0], eye[1], eye[2]), Vector3::create(eye[0], eye[1], eye[2] - 1.0), Vector3::create(0.0, 1.0, 0.0));
		target.draw_queue(renderer, &queue, &view_matrix, &target.sky_projection_matrix)
	};
	let queue_pixels = draw_queue_at(&mut renderer, [0.0; 3]);
	check_near(read_pixel(&queue_pixels, 34, 64), [0.1, 0.2, 0.3], 0.001, "불투명한 상자가 하늘을 가린다");
	check_near(read_pixel(&queue_pixels, 92, 64), read_ray([0.0, 0.0, -1.0], upward, (92, 64), false).map(|value| (1.0 + 0.5 * value) * 0.75), 0.01, "비치는 상자는 하늘 위에 섞인다");
	check_near(read_pixel(&queue_pixels, 64, 110), read_ray([0.0, 0.0, -1.0], upward, (64, 110), false).map(|value| 1.0 + 0.5 * value), 0.01, "빈 자리는 하늘");
	renderer.set_camera_relative_rendering(true);
	let near_pixels = draw_queue_at(&mut renderer, [0.0; 3]);
	assert!(near_pixels == draw_queue_at(&mut renderer, [4000000.0, 1000000.0, -8000000.0]), "시험 실패: 카메라 상대 렌더링의 먼 자리도 같은 하늘");
	renderer.set_camera_relative_rendering(false);

	// 7. 켜지 않은 장면.
	environment_mut(&mut renderer).set_environment_map(None);
	environment_mut(&mut renderer).set_sky_visible(false);
	renderer.set_light([-0.3, -0.5, -1.0], [1.2, 1.1, 0.9], [0.3, 0.35, 0.4], [0.1, 0.1, 0.1]);
	let mixed_material = LitMaterial::new_with_options(LitMaterialOptions { base_color_factor: LIT_BASE_COLOR, metallic_factor: 0.5, roughness_factor: 0.4, ..LitMaterialOptions::default() });
	let draw_mixed = |renderer: &mut ToonRenderer| target.draw_queue(renderer, &build_mixed_queue(&box_mesh, &mixed_material), &target.sphere_view_matrix, &target.sphere_projection_matrix);
	let plain_pixels = draw_mixed(&mut renderer);
	environment_mut(&mut renderer).set_environment_map(Some(&axis_map));
	let environment_pixels = draw_mixed(&mut renderer);
	environment_mut(&mut renderer).set_environment_map(None);
	assert!(plain_pixels == draw_mixed(&mut renderer), "시험 실패: 환경맵을 걸었다 빼면 걸기 전과 비트까지 같다");
	let is_pixel_changed = |column: usize, row: usize| read_pixel(&plain_pixels, column, row) != read_pixel(&environment_pixels, column, row);
	assert!((0..SIZE).all(|row| (0..SIZE / 2).all(|column| !is_pixel_changed(column, row))), "시험 실패: 고르지 않은 툰은 환경맵이 있어도 비트까지 같다");
	let lit_changed_count = (0..SIZE).map(|row| (SIZE / 2..SIZE).filter(|column| is_pixel_changed(*column, row)).count()).sum::<usize>();
	assert!(lit_changed_count > 1000, "시험 실패: Lit 은 환경맵을 받는다 ({})", lit_changed_count);

	// 8. 나눠 짓기. (한 변 32 는 밉 셋이라 19 걸음)
	let sliced_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), EnvironmentMapOptions { resolution: 32, update_step_count: 4 }).expect("나눠 짓는 환경");
	environment_mut(&mut renderer).set_environment_map(Some(&sliced_map));
	let ready_list: Vec<(bool, i32)> = (0..6)
		.map(|_| {
			draw_mixed(&mut renderer);
			(sliced_map.is_ready(), sliced_map.get_reflection_resolution())
		})
		.collect();
	assert_eq!(ready_list, [(false, 0), (false, 0), (false, 0), (false, 0), (true, 32), (true, 32)], "시험 실패: 프레임마다 네 걸음씩 다섯 프레임");
	sliced_map.get_sky_mut().expect("하늘").set_zenith_color([1.0, 0.0, 0.0]);
	draw_mixed(&mut renderer);
	assert_eq!((sliced_map.is_ready(), sliced_map.get_reflection_resolution()), (false, 32), "시험 실패: 다시 짓는 동안 앞의 반사를 쓴다");
	sliced_map.build(gl);
	assert!(sliced_map.is_ready(), "시험 실패: 다시 짓기를 끝낸다");

	// 품질 단계.
	engine.get_quality_settings_mut().set_level(QualityLevel::Low);
	let quality_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), default_options).expect("품질을 따르는 환경");
	environment_mut(&mut renderer).set_environment_map(Some(&quality_map));
	environment_mut(&mut renderer).set_quality_following(QualityItem::EnvironmentReflection, true);
	let low_pixels = draw_mixed(&mut renderer);
	assert_eq!(quality_map.get_reflection_resolution(), 0, "시험 실패: 낮음은 반사 큐브를 짓지 않는다");
	environment_mut(&mut renderer).set_reflection_enabled(false);
	assert!(low_pixels == draw_mixed(&mut renderer), "시험 실패: 낮음은 반사를 끈 것과 같은 화면");
	environment_mut(&mut renderer).set_quality_following(QualityItem::EnvironmentReflection, true);
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);
	let medium_pixels = draw_mixed(&mut renderer);
	assert_eq!(quality_map.get_reflection_resolution(), 128, "시험 실패: 보통의 반사 큐브");
	assert!(low_pixels != medium_pixels, "시험 실패: 보통은 반사를 읽는다");
	engine.get_quality_settings_mut().set_level(QualityLevel::High);
	draw_mixed(&mut renderer);
	assert_eq!(quality_map.get_reflection_resolution(), 256, "시험 실패: 높음의 반사 큐브");
	engine.get_quality_settings_mut().set_level(QualityLevel::Medium);

	// 샘플러 한도. (재질 조각 열하나(여덟만 읽는다)와 내장 다섯이면 열여섯이라 반사를 뺀다)
	environment_mut(&mut renderer).set_environment_map(Some(&axis_map));
	let white_texture = renderer.create_texture(gl, 1, 1, &[255; 4], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() }).expect("흰 텍스처");
	let sampler_name_list: Vec<String> = (0..8).map(|index| format!("probeTexture{}", index)).collect();
	let crowded_material = LitMaterial::new_with_options(LitMaterialOptions {
		name: String::from("crowded"),
		base_color_texture: Some(white_texture),
		normal_texture: Some(white_texture),
		metallic_roughness_texture: Some(white_texture),
		occlusion_texture: Some(white_texture),
		emissive_texture: Some(white_texture),
		uniform_chunk: sampler_name_list.iter().cloned().chain((0..3).map(|index| format!("spareTexture{}", index))).map(|name| format!("uniform sampler2D {};\n", name)).collect(),
		surface_chunk: format!("void applySurface(inout Surface surface) {{ surface.baseColor *= {}; }}", sampler_name_list.iter().map(|name| format!("texture({}, surface.uv).rgb", name)).collect::<Vec<String>>().join(" * ")),
		..LitMaterialOptions::default()
	});
	assert_eq!(crowded_material.get_material_base().get_sampler_count(), 11, "시험 실패: 재질 조각의 샘플러");
	let crowded_texture_list: Vec<(&str, _)> = sampler_name_list.iter().map(|name| (name.as_str(), white_texture)).collect();
	let draw_crowded = |renderer: &mut ToonRenderer| target.draw_sphere(renderer, &sphere_mesh, ToonDrawOptions { mesh_material: Some(&crowded_material), textures: &crowded_texture_list, ..ToonDrawOptions::default() });
	environment_mut(&mut renderer).set_reflection_enabled(true);
	let crowded_pixels = draw_crowded(&mut renderer);
	assert!(read_pixel(&crowded_pixels, 64, 64).iter().all(|value| *value > 0.1), "시험 실패: 샘플러가 많은 재질도 그려진다");
	environment_mut(&mut renderer).set_reflection_enabled(false);
	assert!(crowded_pixels == draw_crowded(&mut renderer), "시험 실패: 샘플러가 한도를 넘으면 반사를 끈 것과 같은 화면");
	environment_mut(&mut renderer).set_reflection_enabled(true);

	// 미리 짓기. (환경맵을 건 뒤 첫 프레임 앞에 맡긴 것이 다 지어진 뒤의 몸과 같으면, 다시 맡겨도 새로 지을 것이 없다)
	let mut prewarm_renderer = ToonRenderer::new(gl).expect("미리 짓기 렌더러");
	prewarm_renderer.set_hdr_output(true);
	let prewarm_map = EnvironmentMap::create_from_sky(gl, ProceduralSky::new(), default_options).expect("미리 짓기 환경");
	environment_mut(&mut prewarm_renderer).set_environment_map(Some(&prewarm_map));
	prewarm_renderer.get_light_set_mut().get_light_response_mut().set_environment_diffuse(true);
	let prewarm_mesh = prewarm_renderer.create_mesh(gl, &box_builder.read_arrays()).expect("상자 모형");
	let prewarm_queue = build_mixed_queue(&prewarm_mesh, &mixed_material);
	let mut prewarm = prewarm_renderer.prewarm_draw_queue(gl, &prewarm_queue);
	prewarm.wait(gl, &mut prewarm_renderer);
	assert!(prewarm.is_ready(), "시험 실패: 미리 짓기가 끝남");
	target.draw_queue(&mut prewarm_renderer, &prewarm_queue, &target.sphere_view_matrix, &target.sphere_projection_matrix);
	assert!(prewarm_map.is_ready(), "시험 실패: 첫 프레임에 환경맵이 지어짐");
	assert_eq!(prewarm_renderer.prewarm_draw_queue(gl, &prewarm_queue).get_total_count(), 0, "시험 실패: 미리 지은 뒤 새로 지을 몸이 없음");
	prewarm_renderer.destroy(gl);

	// 스킨 모형.
	let model_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/assets/ancientmountain/fox.glb")).expect("여우 파일");
	let mut fox_matrix = Matrix4::create_perspective(PI / 3.0, 1.0, 0.1, 2000.0);
	fox_matrix.multiply(&Matrix4::create_look_at(Vector3::create(110.0, 50.0, 0.0), Vector3::create(0.0, 40.0, 0.0), Vector3::up()));
	let create_fox = || {
		let mut skinned_renderer = SkinnedModelRenderer::new(gl, None, None).expect("스킨 모형 렌더러");
		let mut fox = SkinnedModel::load_from_bytes(gl, &model_bytes, &skinned_renderer).expect("여우 모형");
		fox.update(0.0);
		skinned_renderer.set_sun_direction(0.45, 0.76, 0.47);
		skinned_renderer.set_fog_range(3000.0, 8000.0);
		(skinned_renderer, fox)
	};
	let draw_fox = |skinned_renderer: &SkinnedModelRenderer, fox: &mut SkinnedModel| {
		target.bind();
		unsafe {
			gl.enable(glow::DEPTH_TEST);
		}
		skinned_renderer.draw(gl, fox, fox_matrix.get_elements(), Matrix4::create_identity().get_elements(), 110.0, 50.0, 0.0);
		target.read()
	};
	let (mut skinned_renderer, mut fox) = create_fox();
	let plain_fox_pixels = draw_fox(&skinned_renderer, &mut fox);
	skinned_renderer.get_light_environment_mut().set_environment_map(Some(&axis_map));
	assert!(plain_fox_pixels != draw_fox(&skinned_renderer, &mut fox), "시험 실패: 스킨 모형이 환경을 받는다");
	skinned_renderer.get_light_environment_mut().set_environment_map(None);
	assert!(plain_fox_pixels == draw_fox(&skinned_renderer, &mut fox), "시험 실패: 스킨 모형도 환경맵을 빼면 처음 화면");
	skinned_renderer.get_light_environment_mut().set_light([-0.45, -0.76, -0.47], [0.0; 3], [0.0; 3], [0.0; 3]);
	skinned_renderer.get_light_environment_mut().set_environment_map(Some(&furnace_map));
	let metal_material = Rc::new(LitMaterial::new_with_options(LitMaterialOptions { metallic_factor: 1.0, roughness_factor: 0.6, ..LitMaterialOptions::default() }));
	for drawable_index in 0..fox.get_drawable_list().len() {
		fox.set_material(drawable_index, metal_material.clone()).expect("재질 걸기");
	}
	let ratio_list: Vec<f64> = draw_fox(&skinned_renderer, &mut fox).chunks_exact(4).filter(|pixel| pixel[2] > 0.0).map(|pixel| pixel[2] as f64 / 2.0).collect();
	assert!(ratio_list.len() > 500 && ratio_list.iter().all(|ratio| *ratio > 0.98 && *ratio < 1.02), "시험 실패: 스킨 모형의 흰 환경 ({} 화소)", ratio_list.len());

	// 지우기.
	environment_mut(&mut renderer).set_environment_map(Some(&axis_map));
	axis_map.destroy(gl);
	assert!(plain_pixels == draw_mixed(&mut renderer), "시험 실패: 지운 환경맵은 반구로 돌아간다");
	for environment_map in [&furnace_map, &cube_map, &gray_cube_map, &gray_image_map, &sky_map, &sliced_map, &quality_map, &prewarm_map] {
		environment_map.destroy(gl);
	}
	renderer.destroy(gl);
	let error = unsafe { gl.get_error() };
	assert_eq!(error, 0, "시험 실패: GL 오류");
	println!("environmentlight 통과");
}
