//==============================================================================
// 3D 예제 찍기 기준 그림 짓기와 견주기. (원본 vanilla.js tests/graphics3d/capture3dexamples.mjs 와 같은 꼴)
// - 실행: cargo build --examples 뒤 node .github/scripts/capture3dexamples.cjs <저장 폴더> [--compare <기준 폴더>] [예제,예제,...]
// - 구조를 바꾸는 일의 앞뒤로 3D 예제 화면이 바이트까지 같은지 본다. 바꾸기 전에 기준 폴더를 찍고, 바꾼 뒤 새 폴더를 찍으며 --compare 로 기준과 견준다.
// - 예제마다 숨긴 창 찍기 모드(VANILLA_CAPTURE_PATH, VANILLA_CAPTURE_FRAMES, VANILLA_CAPTURE_EXIT=1, 창을 띄우지 않는다)로 두 번 찍어
//   <저장 폴더>/<예제>_<프레임>.png(첫 번)와 capture3d.json(프레임마다 두 번의 SHA-256, 두 번이 같은지)을 쓴다.
//   같은 폴더에 capture3d.json 이 이미 있으면 이번에 찍은 예제만 바꿔 합친다. (예제 몇만 다시 찍을 때)
//   두 번이 다른 프레임은 '흔들림' 이다. (그 예제가 실행마다 같지 않다, 견줄 때 실패로 치지 않고 기준의 두 그림 가운데 하나와 같은지만 알린다)
// - 프레임과 환경 변수는 captureexamples.cjs 의 3D 예제 값과 같다. 빌드한 target/debug/examples 의 실행 파일을 바로 돈다.
// - 견줄 때 두 번 다 같은 기준 프레임이 새 그림과 다르면 끝 코드 1.
//==============================================================================
const childProcess = require("child_process");
const crypto = require("crypto");
const fs = require("fs");
const path = require("path");

const engineDirectory = path.resolve(__dirname, "..", "..");
const targetDirectory = process.env.CARGO_TARGET_DIR ? path.resolve(process.env.CARGO_TARGET_DIR) : path.join(engineDirectory, "target");
const executableSuffix = process.platform === "win32" ? ".exe" : "";
// 예제마다 찍을 프레임과 환경 변수. (captureexamples.cjs 와 같은 값)
const EXAMPLE_LIST = [
	{ name: "toonstyle", frames: [30] },
	{ name: "toonmaterial", frames: [30], environment: { TOON_MATERIAL_FRAME: "60" } },
	{ name: "toonfx", frames: [60] },
	{ name: "toonpost", frames: [60] },
	{ name: "toonshowcase", frames: [60] },
	{ name: "toonview", frames: [60] },
	{ name: "scene3d", frames: [60, 400] },
	{ name: "toonshading", frames: [300] },
	{ name: "modelviewer", frames: [60, 180] },
	{ name: "ancientmountain", frames: [300] },
	{ name: "neonhorizon", frames: [300] },
	{ name: "oldface", frames: [61] },
];
const RUN_COUNT = 2;
const TIMEOUT_MILLISECONDS = 900000;

const argumentList = process.argv.slice(2);
const compareIndex = argumentList.indexOf("--compare");
const baselinePath = compareIndex >= 0 ? path.resolve(argumentList[compareIndex + 1]) : null;
const positionalList = argumentList.filter((argument, index) => !argument.startsWith("--") && (compareIndex < 0 || index !== compareIndex + 1));
if (positionalList.length < 1) {
	console.log("쓰는 법: node .github/scripts/capture3dexamples.cjs <저장 폴더> [--compare <기준 폴더>] [예제,예제,...]");
	process.exit(1);
}
const outputPath = path.resolve(positionalList[0]);
const nameFilterList = positionalList.length > 1 ? positionalList[1].split(",") : null;
const exampleList = EXAMPLE_LIST.filter((example) => nameFilterList === null || nameFilterList.includes(example.name));
fs.mkdirSync(outputPath, { recursive: true });

//==============================================================================
// 예제 하나를 한 번 찍기. (프레임 번호 글 → PNG 바이트)
//==============================================================================
function captureExample(example, runIndex) {
	const executablePath = path.join(targetDirectory, "debug", "examples", example.name + executableSuffix);
	if (!fs.existsSync(executablePath)) {
		throw new Error("실행 파일이 없음 (cargo build --examples): " + executablePath);
	}
	const capturePath = path.join(outputPath, example.name + "_run" + runIndex + "_{frame}.png");
	const environment = Object.assign({}, process.env, example.environment || {}, { VANILLA_CAPTURE_PATH: capturePath, VANILLA_CAPTURE_FRAMES: example.frames.join(","), VANILLA_CAPTURE_EXIT: "1" });
	const result = childProcess.spawnSync(executablePath, [], { cwd: engineDirectory, env: environment, timeout: TIMEOUT_MILLISECONDS, encoding: "utf8" });
	if (result.status !== 0) {
		throw new Error(example.name + " 끝 코드 " + result.status + " " + (result.error ? result.error.message : "") + "\n" + String(result.stderr).slice(-2000));
	}
	const pngTable = {};
	for (const frameNumber of example.frames) {
		const framePath = capturePath.replace("{frame}", String(frameNumber));
		if (!fs.existsSync(framePath)) {
			throw new Error(example.name + " " + frameNumber + " 프레임 그림이 없음");
		}
		pngTable[String(frameNumber)] = fs.readFileSync(framePath);
		fs.rmSync(framePath);
	}
	return pngTable;
}

const resultTable = {};
let hasFailure = false;
try {
	for (const example of exampleList) {
		const runList = [];
		for (let runIndex = 0; runIndex < RUN_COUNT; ++runIndex) {
			runList.push(captureExample(example, runIndex));
		}
		const frameTable = {};
		for (const frameNumber of example.frames) {
			const frameText = String(frameNumber);
			const hashList = runList.map((pngTable) => crypto.createHash("sha256").update(pngTable[frameText]).digest("hex"));
			fs.writeFileSync(path.join(outputPath, example.name + "_" + frameText + ".png"), runList[0][frameText]);
			frameTable[frameText] = { hashList, isStable: new Set(hashList).size === 1 };
		}
		resultTable[example.name] = frameTable;
		console.log(example.name + ": " + example.frames.map((frameNumber) => frameNumber + (frameTable[String(frameNumber)].isStable ? " 같음" : " 흔들림")).join(", "));
	}
}
catch (error) {
	hasFailure = true;
	console.log("찍기 실패: " + error.message);
}
const capturePath = path.join(outputPath, "capture3d.json");
const savedExampleTable = fs.existsSync(capturePath) ? JSON.parse(fs.readFileSync(capturePath, "utf8")).examples : {};
fs.writeFileSync(capturePath, JSON.stringify({ engine: "vanilla-engine", examples: Object.assign(savedExampleTable, resultTable) }, null, "\t") + "\n");

// 기준과 견주기.
if (baselinePath !== null && !hasFailure) {
	const baselineTable = JSON.parse(fs.readFileSync(path.join(baselinePath, "capture3d.json"), "utf8")).examples;
	for (const [exampleName, frameTable] of Object.entries(resultTable)) {
		for (const [frameText, frame] of Object.entries(frameTable)) {
			const baselineFrame = baselineTable[exampleName] !== undefined ? baselineTable[exampleName][frameText] : undefined;
			if (baselineFrame === undefined) {
				console.log("견줌 " + exampleName + " " + frameText + ": 기준에 없음");
				continue;
			}
			const isSame = frame.hashList.some((hash) => baselineFrame.hashList.includes(hash));
			if (baselineFrame.isStable && frame.isStable) {
				console.log("견줌 " + exampleName + " " + frameText + ": " + (frame.hashList[0] === baselineFrame.hashList[0] ? "같음" : "다름"));
				hasFailure = hasFailure || frame.hashList[0] !== baselineFrame.hashList[0];
			}
			else {
				console.log("견줌 " + exampleName + " " + frameText + ": 흔들림 (기준 그림 가운데 같은 것 " + (isSame ? "있음" : "없음") + ")");
			}
		}
	}
}
// 끝 코드만 정하고 스스로 끝나게 둔다. (node 25 에서 process.exit 는 V8 힙을 닫기 전에 일꾼 스레드를 기다려, 백그라운드 컴파일이 GC 를 기다리던 중이면 영영 멈춘다. 보통 끝내기는 힙을 닫으며 그 기다림을 풀어 준다)
process.exitCode = hasFailure ? 1 : 0;
