//==============================================================================
// 같은 예제를 두 이름표로 찍은 그림을 화소로 견준다. (captureexamples.cjs 가 <이름표>_<예제>_<프레임>.png 로 남긴 것)
// - 실행: node .github/scripts/comparecaptures.cjs <저장 폴더> <기준 이름표> <견줄 이름표> [같아야 하는 예제,예제,...] [눈에 띄는 비율의 끝] [모서리 밖 비율의 끝]
// - 그림마다 다른 화소 수, 눈에 띄게 다른 화소 수(채널 차이 NOTICEABLE_DIFFERENCE 넘음), 가장 큰 채널 차이를 찍고 <견줄 이름표>_compare.json 에도 쓴다.
//   눈에 띄는 화소 가운데 모서리 밖의 수도 찍는다. 기준의 둘레 3x3 에 있는 색들의 사이에 들면 모서리로 친다. (드라이버마다 멀티샘플의 표본 자리가 달라 곡선 가장자리의 짙기가 갈린다)
// - 눈에 띄게 다른 화소가 있는 그림은 차이를 열 배로 밝힌 <견줄 이름표>_<예제>_<프레임>_difference.png 를 남긴다.
// - 그리는 드라이버가 다르면 가장자리의 반올림이 갈리므로 다름을 실패로 치지 않는다. 짝이 없는 그림과 크기가 다른 그림만 끝 코드 1.
//   같아야 하는 예제의 이름을 주면, 그 예제의 그림은 눈에 띄게 다른 화소가 하나라도 있으면 실패로 친다. 비율의 끝 둘을 주면 거기까지는 봐준다. (그림의 화소 수에 대한 비율, 0.01 이면 1%)
//==============================================================================
const fs = require("fs");
const path = require("path");
const { PNG } = require("pngjs");

const NOTICEABLE_DIFFERENCE = 8;
const DIFFERENCE_SCALE = 10;

const [directoryText, baseTag, otherTag, strictText, noticeableRatioText, interiorRatioText] = process.argv.slice(2);
if (!directoryText || !baseTag || !otherTag) {
	console.log("쓰는 법: node .github/scripts/comparecaptures.cjs <저장 폴더> <기준 이름표> <견줄 이름표> [같아야 하는 예제,예제,...] [눈에 띄는 비율의 끝] [모서리 밖 비율의 끝]");
	process.exit(2);
}
const directory = path.resolve(directoryText);
const strictNameList = (strictText || "").split(",").map((name) => name.trim()).filter((name) => name !== "");
const [noticeableRatio, interiorRatio] = [noticeableRatioText, interiorRatioText].map((text) => Number(text) || 0);
const nameList = fs.readdirSync(directory).filter((fileName) => fileName.startsWith(baseTag + "_") && fileName.endsWith(".png")).map((fileName) => fileName.slice(baseTag.length + 1, -4)).sort();
const resultList = [];
let failureCount = 0;

//==============================================================================
// 다른 화소가 모서리의 짙기만 다른 것인지. (채널마다 기준의 둘레 3x3 의 가장 작은 값과 큰 값 사이면 true)
//==============================================================================
function isEdgePixel(base, other, index) {
	const x = index / 4 % base.width;
	const y = Math.floor(index / 4 / base.width);
	for (let channel = 0; channel < 4; channel++) {
		let minimum = 255;
		let maximum = 0;
		for (let row = Math.max(0, y - 1); row <= Math.min(base.height - 1, y + 1); row++) {
			for (let column = Math.max(0, x - 1); column <= Math.min(base.width - 1, x + 1); column++) {
				const value = base.data[(row * base.width + column) * 4 + channel];
				minimum = Math.min(minimum, value);
				maximum = Math.max(maximum, value);
			}
		}
		const value = other.data[index + channel];
		if (value < minimum - NOTICEABLE_DIFFERENCE || value > maximum + NOTICEABLE_DIFFERENCE) {
			return false;
		}
	}
	return true;
}

for (const name of nameList) {
	const otherPath = path.join(directory, `${otherTag}_${name}.png`);
	if (!fs.existsSync(otherPath)) {
		console.log(`${name}: 짝 없음`);
		resultList.push({ name, error: "짝 없음" });
		failureCount += 1;
		continue;
	}
	const base = PNG.sync.read(fs.readFileSync(path.join(directory, `${baseTag}_${name}.png`)));
	const other = PNG.sync.read(fs.readFileSync(otherPath));
	if (base.width !== other.width || base.height !== other.height) {
		console.log(`${name}: 크기 다름 ${base.width}x${base.height}, ${other.width}x${other.height}`);
		resultList.push({ name, error: "크기 다름" });
		failureCount += 1;
		continue;
	}
	const difference = new PNG({ width: base.width, height: base.height });
	let differentCount = 0;
	let noticeableCount = 0;
	let interiorCount = 0;
	let maximumDifference = 0;
	for (let index = 0; index < base.data.length; index += 4) {
		let pixelDifference = 0;
		for (let channel = 0; channel < 4; channel++) {
			const channelDifference = Math.abs(base.data[index + channel] - other.data[index + channel]);
			pixelDifference = Math.max(pixelDifference, channelDifference);
			difference.data[index + channel] = channel === 3 ? 255 : Math.min(255, channelDifference * DIFFERENCE_SCALE);
		}
		differentCount += pixelDifference > 0 ? 1 : 0;
		if (pixelDifference > NOTICEABLE_DIFFERENCE) {
			noticeableCount += 1;
			interiorCount += isEdgePixel(base, other, index) ? 0 : 1;
		}
		maximumDifference = Math.max(maximumDifference, pixelDifference);
	}
	const pixelCount = base.width * base.height;
	if (noticeableCount > 0) {
		fs.writeFileSync(path.join(directory, `${otherTag}_${name}_difference.png`), PNG.sync.write(difference));
	}
	// 그림의 이름은 <예제>_<프레임> 이다.
	const isFailed = (noticeableCount > pixelCount * noticeableRatio || interiorCount > pixelCount * interiorRatio) && strictNameList.includes(name.slice(0, name.lastIndexOf("_")));
	failureCount += isFailed ? 1 : 0;
	console.log(`${isFailed ? "실패 " : ""}${name}: 다른 화소 ${(differentCount / pixelCount * 100).toFixed(3)}%, 눈에 띄는 화소 ${noticeableCount} (${(noticeableCount / pixelCount * 100).toFixed(3)}%), 모서리 밖 ${interiorCount}, 가장 큰 차이 ${maximumDifference}`);
	resultList.push({ name, pixelCount, differentCount, noticeableCount, interiorCount, maximumDifference });
}
fs.writeFileSync(path.join(directory, `${otherTag}_compare.json`), JSON.stringify(resultList, null, "\t"));
console.log(`그림 ${nameList.length}, 실패 ${failureCount}`);
process.exit(failureCount > 0 || nameList.length === 0 ? 1 : 0);
