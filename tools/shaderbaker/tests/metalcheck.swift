// 구운 MSL 을 맥의 Metal 로 확인하는 프로그램. (창 없음, tests/metal.rs 가 지어 부른다)
// - check <폴더>: <이름>.vert.msl 과 <이름>.frag.msl 짝마다 라이브러리를 짓고 파이프라인까지 잇는다. <이름>.outputs 에는 색 판마다 한 줄로 번호와 성분(float, int, uint)이 있다.
//   <이름>.vert.metallib 처럼 미리 컴파일한 것이 있으면 글을 짓지 않고 그것을 읽는다. 화면의 축을 더한 조각이면 화면의 함수로도 잇는다.
// - draw <폴더> <이름>...: <이름>.scene 대로 텍스처에 그려 <이름>.raw(RGBA8, 첫 행부터)로 쓴다. 뒤 장면은 앞 장면의 그림을 텍스처로 읽을 수 있다.
// - 자리와 축은 src/core/graphicsdevice/shaderpack.rs 머리말의 약속을 따른다. Metal 백엔드가 할 일의 보기이기도 하다.
import Foundation
import Metal

let imageSize = 64
let vertexBufferSlot = 30
let device = MTLCreateSystemDefaultDevice()!
let options = MTLCompileOptions()
options.languageVersion = .version2_3

func readText(_ path: String) throws -> String {
	return try String(contentsOfFile: path, encoding: .utf8)
}

// 화면의 축을 더한 글인지. (shaderpack.rs 의 '화면에 바로 그리는 Metal 의 조각 셰이더')
func hasScreenAxis(_ path: String) throws -> Bool {
	return try readText(path).contains("vanillaIsScreen")
}

// 나눠 쓰는 모서리를 바르게 칠하는 글인지. (shaderpack.rs 의 '나눠 쓰는 모서리와 Metal 의 조각 셰이더')
func hasEdgeGuard(_ path: String) throws -> Bool {
	return try readText(path).contains("vanillaReadsBarycentric")
}

func createFunction(_ path: String, isScreen: Bool = false) throws -> MTLFunction {
	let libraryPath = path.replacingOccurrences(of: ".msl", with: ".metallib")
	let library = FileManager.default.fileExists(atPath: libraryPath) ? try device.makeLibrary(URL: URL(fileURLWithPath: libraryPath)) : try device.makeLibrary(source: readText(path), options: options)
	if try !hasScreenAxis(path) && !hasEdgeGuard(path) {
		return library.makeFunction(name: "main0")!
	}
	let values = MTLFunctionConstantValues()
	var isScreenValue = isScreen
	values.setConstantValue(&isScreenValue, type: .bool, index: 0)
	var isEdgeGuarded = device.supportsFamily(.apple1) && device.supportsShaderBarycentricCoordinates
	values.setConstantValue(&isEdgeGuarded, type: .bool, index: 1)
	return try library.makeFunction(name: "main0", constantValues: values)
}

// 오류의 첫 줄. (Metal 컴파일러의 글은 길다)
func readFirstError(_ error: Error) -> String {
	let text = String(describing: error)
	return (text.split(separator: "\n").first { $0.contains("error:") }.map(String.init) ?? text).prefix(300).description
}

func checkPairs(_ folder: String) throws {
	let names = try FileManager.default.contentsOfDirectory(atPath: folder).filter { $0.hasSuffix(".vert.msl") }.map { String($0.dropLast(9)) }.sorted()
	var functionTable: [String: MTLFunction] = [:]
	var librarySeconds = 0.0, pipelineSeconds = 0.0
	// 같은 글은 한 번만 짓는다. (파일은 짝마다 있다)
	func readFunction(_ path: String) throws -> MTLFunction {
		let text = try readText(path)
		if let function = functionTable[text] {
			return function
		}
		let start = Date()
		let function = try createFunction(path)
		librarySeconds += Date().timeIntervalSince(start)
		functionTable[text] = function
		return function
	}
	for name in names {
		do {
			let descriptor = MTLRenderPipelineDescriptor()
			descriptor.vertexFunction = try readFunction(folder + "/" + name + ".vert.msl")
			descriptor.fragmentFunction = try readFunction(folder + "/" + name + ".frag.msl")
			let vertexDescriptor = MTLVertexDescriptor()
			let formats: [MTLDataType: MTLVertexFormat] = [.float: .float, .float2: .float2, .float3: .float3, .float4: .float4, .uint: .uint, .uint2: .uint2, .uint3: .uint3, .uint4: .uint4, .int: .int, .int2: .int2, .int3: .int3, .int4: .int4]
			let attributes = (descriptor.vertexFunction!.vertexAttributes ?? []).filter { $0.isActive }
			for (index, attribute) in attributes.enumerated() {
				vertexDescriptor.attributes[attribute.attributeIndex].format = formats[attribute.attributeType]!
				vertexDescriptor.attributes[attribute.attributeIndex].offset = index * 16
				vertexDescriptor.attributes[attribute.attributeIndex].bufferIndex = vertexBufferSlot
			}
			if !attributes.isEmpty {
				vertexDescriptor.layouts[vertexBufferSlot].stride = attributes.count * 16
			}
			descriptor.vertexDescriptor = vertexDescriptor
			for line in try readText(folder + "/" + name + ".outputs").split(separator: "\n") {
				let words = line.split(separator: " ")
				descriptor.colorAttachments[Int(words[0])!].pixelFormat = words[1] == "uint" ? .rgba16Uint : words[1] == "int" ? .rgba16Sint : .rgba16Float
			}
			descriptor.depthAttachmentPixelFormat = .depth32Float
			let start = Date()
			_ = try device.makeRenderPipelineState(descriptor: descriptor)
			pipelineSeconds += Date().timeIntervalSince(start)
			if try hasScreenAxis(folder + "/" + name + ".frag.msl") {
				descriptor.fragmentFunction = try createFunction(folder + "/" + name + ".frag.msl", isScreen: true)
				_ = try device.makeRenderPipelineState(descriptor: descriptor)
			}
			print("ok", name)
		}
		catch {
			print("failed", name, readFirstError(error).replacingOccurrences(of: "\n", with: " "))
		}
	}
	print(String(format: "time 라이브러리 %d 개 %.2f 초, 파이프라인 %d 개 %.2f 초", functionTable.count, librarySeconds, names.count, pipelineSeconds))
}

func createTarget(_ format: MTLPixelFormat) -> MTLTexture {
	let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: imageSize, height: imageSize, mipmapped: false)
	descriptor.usage = [.renderTarget, .shaderRead]
	descriptor.storageMode = format == .depth32Float ? .private : .shared
	return device.makeTexture(descriptor: descriptor)!
}

func drawScenes(_ folder: String, _ names: [String]) throws {
	let queue = device.makeCommandQueue()!
	var pictureTable: [String: MTLTexture] = [:]
	for name in names {
		let path = folder + "/" + name
		var topology = MTLPrimitiveType.triangle, count = 3, stride = 0
		var isCulled = false, hasDepth = false
		let vertexDescriptor = MTLVertexDescriptor()
		let descriptor = MTLRenderPipelineDescriptor()
		let pass = MTLRenderPassDescriptor()
		var textures: [(Int, MTLTexture)] = []
		for line in try readText(path + ".scene").split(separator: "\n") {
			let words = line.split(separator: " ").map(String.init)
			switch words[0] {
			case "topology":
				topology = words[1] == "point" ? .point : .triangle
			case "count":
				count = Int(words[1])!
			case "cull":
				isCulled = true
			case "depth":
				hasDepth = true
			case "stride":
				stride = Int(words[1])!
			case "attribute":
				let formats: [String: MTLVertexFormat] = ["float2": .float2, "float3": .float3, "float4": .float4, "uint4": .uint4, "int1": .int]
				vertexDescriptor.attributes[Int(words[1])!].format = formats[words[2]]!
				vertexDescriptor.attributes[Int(words[1])!].offset = Int(words[3])!
				vertexDescriptor.attributes[Int(words[1])!].bufferIndex = vertexBufferSlot
			case "picture":
				textures.append((Int(words[1])!, pictureTable[words[2]]!))
			case "texture":
				// texture <자리> <flat 이나 cube> <한 변> <파일>. (첫 행부터, 큐브는 면의 차례)
				let size = Int(words[3])!
				let isCube = words[2] == "cube"
				let textureDescriptor = isCube ? MTLTextureDescriptor.textureCubeDescriptor(pixelFormat: .rgba8Unorm, size: size, mipmapped: false) : MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: size, height: size, mipmapped: false)
				let texture = device.makeTexture(descriptor: textureDescriptor)!
				let bytes = [UInt8](try Data(contentsOf: URL(fileURLWithPath: folder + "/" + words[4])))
				for face in 0..<(isCube ? 6 : 1) {
					bytes.withUnsafeBytes { pointer in
						texture.replace(region: MTLRegionMake2D(0, 0, size, size), mipmapLevel: 0, slice: face, withBytes: pointer.baseAddress! + face * size * size * 4, bytesPerRow: size * 4, bytesPerImage: size * size * 4)
					}
				}
				textures.append((Int(words[1])!, texture))
			default:
				fatalError("모르는 줄: " + line)
			}
		}
		if stride > 0 {
			vertexDescriptor.layouts[vertexBufferSlot].stride = stride
			descriptor.vertexDescriptor = vertexDescriptor
		}
		descriptor.vertexFunction = try createFunction(path + ".vert.msl")
		descriptor.fragmentFunction = try createFunction(path + ".frag.msl")
		descriptor.colorAttachments[0].pixelFormat = .rgba8Unorm
		let picture = createTarget(.rgba8Unorm)
		pass.colorAttachments[0].texture = picture
		pass.colorAttachments[0].loadAction = .clear
		pass.colorAttachments[0].storeAction = .store
		pass.colorAttachments[0].clearColor = MTLClearColorMake(0, 0, 0, 0)
		if hasDepth {
			descriptor.depthAttachmentPixelFormat = .depth32Float
			pass.depthAttachment.texture = createTarget(.depth32Float)
			pass.depthAttachment.loadAction = .clear
			pass.depthAttachment.clearDepth = 1
		}
		let commandBuffer = queue.makeCommandBuffer()!
		let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: pass)!
		encoder.setRenderPipelineState(try device.makeRenderPipelineState(descriptor: descriptor))
		// 앞면은 GL 의 시계 반대 방향이다. 판의 첫 행이 아래라 Metal 이 보는 방향은 반대다.
		encoder.setFrontFacing(.clockwise)
		encoder.setCullMode(isCulled ? .back : .none)
		encoder.setViewport(MTLViewport(originX: 0, originY: 0, width: Double(imageSize), height: Double(imageSize), znear: 0, zfar: 1))
		if hasDepth {
			let depthDescriptor = MTLDepthStencilDescriptor()
			depthDescriptor.depthCompareFunction = .less
			depthDescriptor.isDepthWriteEnabled = true
			encoder.setDepthStencilState(device.makeDepthStencilState(descriptor: depthDescriptor)!)
		}
		if let bytes = FileManager.default.contents(atPath: path + ".attributes") {
			encoder.setVertexBuffer(device.makeBuffer(bytes: [UInt8](bytes), length: bytes.count), offset: 0, index: vertexBufferSlot)
		}
		if let bytes = FileManager.default.contents(atPath: path + ".vert.uniform") {
			encoder.setVertexBytes([UInt8](bytes), length: bytes.count, index: 0)
		}
		if let bytes = FileManager.default.contents(atPath: path + ".frag.uniform") {
			encoder.setFragmentBytes([UInt8](bytes), length: bytes.count, index: 0)
		}
		let samplerDescriptor = MTLSamplerDescriptor()
		let sampler = device.makeSamplerState(descriptor: samplerDescriptor)!
		for (slot, texture) in textures {
			encoder.setFragmentTexture(texture, index: slot)
			encoder.setFragmentSamplerState(sampler, index: slot)
		}
		encoder.drawPrimitives(type: topology, vertexStart: 0, vertexCount: count)
		encoder.endEncoding()
		commandBuffer.commit()
		commandBuffer.waitUntilCompleted()
		if let error = commandBuffer.error {
			fatalError(String(describing: error))
		}
		var pixels = [UInt8](repeating: 0, count: imageSize * imageSize * 4)
		picture.getBytes(&pixels, bytesPerRow: imageSize * 4, from: MTLRegionMake2D(0, 0, imageSize, imageSize), mipmapLevel: 0)
		try Data(pixels).write(to: URL(fileURLWithPath: path + ".raw"))
		pictureTable[name] = picture
	}
}

print("device", device.name)
do {
	if CommandLine.arguments[1] == "check" {
		try checkPairs(CommandLine.arguments[2])
	}
	else {
		try drawScenes(CommandLine.arguments[2], Array(CommandLine.arguments[3...]))
	}
}
catch {
	print("failed", readFirstError(error))
	exit(1)
}
