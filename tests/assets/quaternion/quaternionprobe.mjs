// 원본(vanilla.js) Quaternion 의 결과를 헤드리스 크롬에서 뽑아 quaternion.txt 에 줄마다 `이름 | 인자의 f64 비트 | 결과의 f64 비트`(16 진수, 빈칸으로 가름)로 쓴다.
// 러스트 시험(src/base/quaternion.rs 의 quaternion_matches_original_bits)이 읽어 비트까지 견준다.
// 원본의 sin, cos, acos 는 브라우저의 것이라 node 가 아니라 크롬에서 뽑는다. (node 는 V8 판에 따라 끝자리가 다르다)
// 쓰는 법: NODE_PATH=$(npm root -g) node quaternionprobe.mjs <원본 저장소 경로>
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import url from "node:url";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const puppeteer = require("puppeteer-core");
const repositoryPath = path.resolve(process.argv[2]);
const outputPath = path.join(path.dirname(url.fileURLToPath(import.meta.url)), "quaternion.txt");

const server = http.createServer((request, response) => {
	const pathname = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
	if (pathname === "/") {
		response.writeHead(200, { "content-type": "text/html; charset=utf-8" });
		response.end("<!DOCTYPE html><meta charset=\"utf-8\">");
		return;
	}
	const filePath = path.join(repositoryPath, pathname);
	if (!filePath.startsWith(repositoryPath + path.sep) || !fs.existsSync(filePath)) {
		response.writeHead(404);
		response.end();
		return;
	}
	response.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
	response.end(fs.readFileSync(filePath));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));

const browser = await puppeteer.launch({ channel: "chrome", headless: true, args: ["--mute-audio"] });
try {
	const page = await browser.newPage();
	await page.goto("http://127.0.0.1:" + server.address().port + "/");
	const lineList = await page.evaluate(async () => {
		const { Quaternion } = await import("/src/base/quaternion.js");
		const readBits = (values) => Array.from(new BigUint64Array(new Float64Array(values).buffer), (value) => value.toString(16).padStart(16, "0")).join(" ");
		const readComponents = (quaternion) => [quaternion.x, quaternion.y, quaternion.z, quaternion.w];
		const lines = [];
		const addLine = (name, inputs, quaternion) => lines.push(name + " | " + readBits(inputs) + " | " + readBits(readComponents(quaternion)));

		// 오일러 각에서 짓기. (작은 각, 큰 각, 한 바퀴를 넘는 각)
		const eulerList = [];
		for (let index = 0; index < 48; index++) {
			eulerList.push([(index * 37 % 101 - 50) * 0.137, (index * 53 % 97 - 48) * 0.091, (index * 71 % 89 - 44) * 0.213]);
		}
		eulerList.push([0, 0, 0], [Math.PI, 0, 0], [0, Math.PI / 2, 0], [1.0e-9, -2.0e-5, 0.003]);
		const rotationList = eulerList.map((angles) => Quaternion.createFromEuler(...angles));
		eulerList.forEach((angles, index) => addLine("euler", angles, rotationList[index]));

		// 구면 보간. (먼 회전, 반대 부호, 가까운 회전의 선형 갈래, 같은 회전, 정반대 회전, 0 ~ 1 밖의 시간)
		const timeList = [0, 0.1, 0.25, 1 / 3, 0.5, 0.7, 0.9999, 1];
		const addSlerp = (name, from, to, times) => {
			for (const time of times) {
				addLine(name, [...readComponents(from), ...readComponents(to), time], Quaternion.slerp(from, to, time));
			}
		};
		for (let index = 0; index + 1 < rotationList.length; index++) {
			const from = rotationList[index];
			const to = rotationList[index + 1];
			addSlerp("slerp", from, to, timeList);
			addSlerp("slerp", from, Quaternion.create(-to.x, -to.y, -to.z, -to.w), [0.37, 0.83]);
			const near = from.multiply(Quaternion.createFromEuler(0.003 * (index % 7), 0.002, -0.004)).normalize();
			addSlerp("slerp", from, near, [0.2, 0.6]);
			addSlerp("slerp", from, Quaternion.create(-near.x, -near.y, -near.z, -near.w), [0.45]);
			addLine("multiply", [...readComponents(from), ...readComponents(to)], from.multiply(to));
			const scaled = [from.x * 3.7, from.y * 3.7, from.z * 3.7, from.w * 3.7];
			addLine("normalize", scaled, Quaternion.create(...scaled).normalize());
		}
		const identity = Quaternion.identity();
		addSlerp("slerp", identity, identity, [0, 0.5, 1]);
		addSlerp("slerp", identity, Quaternion.create(1, 0, 0, 0), timeList);
		addSlerp("slerp", rotationList[3], rotationList[9], [-0.25, 1.5]);
		return lines;
	});
	fs.writeFileSync(outputPath, lineList.join("\n") + "\n");
	console.log(await browser.version(), lineList.length + " 줄", outputPath);
}
finally {
	await browser.close();
	server.close();
}
