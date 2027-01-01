# External Dependencies

These are the crates the engine uses directly. (Including those used by the reflection macro crate `macros/`) Versions are from `Cargo.lock`, and licenses are what is written in each crate's `Cargo.toml`. All direct dependencies except symphonia use permissive licenses such as MIT, Apache-2.0, Zlib, BSD, ISC, and Unicode-3.0. (self_cell is dual-licensed: you choose Apache-2.0 or GPL-2.0) symphonia, used for desktop audio decoding, is MPL-2.0, a weak file-level copyleft. Chrome, which the original uses, also decodes FLAC, MP3, PCM, and Vorbis for decodeAudioData with the same symphonia 0.6 and ships it under MPL-2.0 as it is, and the engine chose it to use the same decoder as Chrome.

Building with the external platform branch (cfg `vanilla_external_platform`) drops the desktop window, input, sound and font crates (winit, glutin, arboard, gilrs, cpal, sys-locale and the per-operating-system font crates). (the "Attaching an External Platform" chapter)

**Desktop and web, common**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [glow](https://crates.io/crates/glow) | 0.18.0 | `core/graphic.rs`, `graphics3d/`, `effect/` | A GL binding that wraps OpenGL 3.3 and WebGL2 in one API. All rendering runs on it | MIT / Apache-2.0 / Zlib |
| [fontdue](https://crates.io/crates/fontdue) | 0.9.5 | `core/textshaping.rs`, `core/textstringtexturecache.rs` | Desktop glyph rasterization. (On Mac, CoreText bakes like Chrome, and on the web the browser Canvas2D does) | MIT / Apache-2.0 / Zlib |
| [skrifa](https://crates.io/crates/skrifa) | 0.50.0 | `core/textshaping.rs` | Glyph outlines with variable-font axis values. Draws fonts such as the Mac SFNS that fontdue and ttf-parser cannot (Chrome uses skrifa too) | MIT / Apache-2.0 |
| [self_cell](https://crates.io/crates/self_cell) | 1.3.0 | `core/textshaping.rs` | Holds the font bytes and the rustybuzz face that borrows them in one value, so unloading a font gives the bytes back too | Apache-2.0 / GPL-2.0 |
| [wuff](https://crates.io/crates/wuff) | 0.2.10 | `core/textstringtexturecache.rs` | WOFF and WOFF2 web font decoding | MIT |
| [rustybuzz](https://crates.io/crates/rustybuzz) | 0.20.1 | `core/textshaping.rs`, `core/colorglyph.rs` | Text shaping (a port of HarfBuzz). Places Arabic joining, ligatures, kerning, and combining marks like a browser. A version with scale and axis-value normalization added, to compute positions at 16.16 scale like Chrome, is kept in the repository at `third_party/rustybuzz`, and the ttf-parser 0.25.1 it uses, with the pair-kerning device table fixed, is kept at `third_party/ttf-parser` (MIT, and ttf-parser is MIT / Apache-2.0). The color glyph tables (sbix, CBDT, COLR) are read with the re-exported ttf-parser | MIT |
| [unicode-bidi](https://crates.io/crates/unicode-bidi) | 0.3.18 | `core/textshaping.rs` | Bidirectional ordering (UAX #9). The drawing order of right-to-left text and mixed text | MIT / Apache-2.0 |
| [unicode-properties](https://crates.io/crates/unicode-properties) | 0.1.5 | `core/textshaping.rs` | Emoji properties (UTS #51 Emoji_Presentation) and general categories. Decides whether a grapheme cluster is drawn with a color emoji font, and attaches combining marks to the previous character when shaping word by word like the Chrome canvas | MIT / Apache-2.0, Unicode-3.0 |
| [unicode-script](https://crates.io/crates/unicode-script) | 0.5.9 | `core/textshaping.rs` | The script of a character. Used when splitting words like the Chrome canvas | MIT / Apache-2.0 |
| [unicode-segmentation](https://crates.io/crates/unicode-segmentation) | 1.13.3 | `core/component/text.rs`, `core/textshaping.rs`, `misc/typewriter.rs`, `misc/dynamicfont.rs` | Grapheme cluster splitting (UAX #29). Line wrapping and the displayed character count do not split final consonants, combining marks, or emoji clusters | MIT / Apache-2.0 |
| [image](https://crates.io/crates/image) | 0.25.10 | `core/image.rs`, `graphics3d/litmaterial.rs`, `graphics3d/toon/glbmeshreader.rs`, `core/colorglyph.rs`, window icon, screen capture | png, webp, gif, bmp, and ico decoding and PNG saving (only these five formats are enabled. JPEG is the engine decoder `core/jpegimage.rs`). Also decodes the PNG glyphs of color emoji fonts (sbix, CBDT) | MIT / Apache-2.0 |
| [png](https://crates.io/crates/png) | 0.18.1 | `core/colorprofile.rs` | Reading the color chunks of PNG (cICP, iCCP, sRGB, gAMA, cHRM). The same version image already uses, and Chrome's Skia SkPngRustCodec also reads with the same png 0.18 | MIT / Apache-2.0 |
| [slotmap](https://crates.io/crates/slotmap) | 1.1.1 | `core/node/nodetree.rs` | Node storage. Makes the generational handle `NodeId` | Zlib |
| [serde_json](https://crates.io/crates/serde_json) | 1.0.154 | JSON assets, timelines, animators, particle settings, localization, local storage, animation clips, atlases, WebSocket messages, UI documents (scene files) | JSON parsing and saving. Object keys keep their written order (preserve_order) | MIT / Apache-2.0 |
| [flate2](https://crates.io/crates/flate2) | 1.1.11 | `graphics3d/fbxloader.rs` | Decompression of FBX compressed arrays (zlib). A pure Rust backend, so it runs on wasm too | MIT / Apache-2.0 |
| [web-time](https://crates.io/crates/web-time) | 1.1.0 | `core/engine.rs`, `base/math.rs` and others | The frame clock and random seed. Desktop uses `std::time` and the web uses `performance.now()` through the same API | MIT / Apache-2.0 |
| [ewebsock](https://crates.io/crates/ewebsock) | 0.8.0 | `web/websocketclient.rs` | WebSocket. Desktop uses tungstenite (wss through rustls with the `tls` feature), and the web uses the browser WebSocket | MIT / Apache-2.0 |

**Reflection macros (`macros/`, they run only at compile time and are not in the game executable)**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [syn](https://crates.io/crates/syn) | 2.0.119 | `macros/src/lib.rs` | Reads the impl blocks and function forms marked with `#[reflect]` (full, visit, visit-mut features) | MIT / Apache-2.0 |
| [quote](https://crates.io/crates/quote) | 1.0.47 | `macros/src/lib.rs` | Writes the reflection implementation code | MIT / Apache-2.0 |
| [proc-macro2](https://crates.io/crates/proc-macro2) | 1.0.107 | `macros/src/lib.rs` | The token stream syn and quote use | MIT / Apache-2.0 |

**Desktop only**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [winit](https://crates.io/crates/winit) | 0.30.13 | `platform/desktop.rs` | Windows, keyboard, mouse, touch, IME events, and the event loop | Apache-2.0 |
| [glutin](https://crates.io/crates/glutin), [glutin-winit](https://crates.io/crates/glutin-winit) | 0.32.3, 0.5.0 | `platform/desktop.rs` | Creating an OpenGL 3.3 core context (depth 24, stencil 8) | Apache-2.0, MIT |
| [raw-window-handle](https://crates.io/crates/raw-window-handle) | 0.6.2 | `platform/desktop.rs`, `platform/desktop/windowsplatform.rs` | Passes the winit window to glutin and to Windows window subclassing | MIT / Apache-2.0 / Zlib |
| [gilrs](https://crates.io/crates/gilrs) | 0.11.2 | `core/gamepadmanager.rs` | Gamepad input and vibration (Linux, Windows). Converts OS input into the W3C Standard Gamepad form. The web reads `navigator.getGamepads()` directly like the original | MIT / Apache-2.0 |
| [cpal](https://crates.io/crates/cpal) | 0.18.2 | `platform/audio/desktop.rs` | The default output device. The mixer on top of it (sources, GainNode, StereoPannerNode, buses, the beep OscillatorNode) is built by the engine with the same calculations as Chrome WebAudio (`platform/audio/mixer.rs`, `oscillator.rs`). Instead of the realtime feature (audio_thread_priority, MPL-2.0), the engine sets the audio thread priority through OS APIs like Chrome (`platform/audio/threadpriority.rs`) | Apache-2.0 |
| [rustfft](https://crates.io/crates/rustfft) | 6.4.1 | `platform/audio/hrtf/fftframe.rs` | The FFT for the HRTF convolution of spatial sound PannerNode and kernel interpolation. Chrome 158's FFTFrame calls the same version with the same features (avx, sse, neon), so the values match. It is a version symphonia already pulled in, so no extra crate is fetched | MIT / Apache-2.0 |
| [symphonia](https://crates.io/crates/symphonia) | 0.6.1 | `platform/audio/decode/` | Audio decoding. Decodes FLAC, MP3, PCM, and Vorbis with the same decoder as Chrome decodeAudioData (with the same features Chrome turns on), and also AAC and containers (wav, ogg, mkv (webm), isomp4 (m4a), flac, mp3, adts) | MPL-2.0 |
| [oxideav-aac](https://github.com/OxideAV/oxideav-aac) | 0.1.7 (repository eac68f3) | `platform/audio/decode/aac.rs` | HE-AAC (SBR, PS) and AAC with three or more channels. A pure Rust decoder written from the ISO/IEC 14496-3 specification, which decodes what symphonia's AAC does not accept, like Chrome. The real-valued output before rounding to integers is not yet in the crates.io version, so it is pinned to a repository commit (oxideav-core 0.1.43 comes with it) | MIT |
| [opus-pure](https://crates.io/crates/opus-pure) | 0.2.5 | `platform/audio/decode/opus.rs` | Opus decoding. A port of libopus to Rust, registered in the symphonia codec registry as an engine decoder (Chrome decodes with libopus). It has no C build, so the Windows-target check works on Mac | BSD-3-Clause |
| [resvg](https://crates.io/crates/resvg) | 0.50.0 | `core/image.rs`, `animation/timeline.rs` | Reads SVG images with usvg and draws them with tiny-skia | MIT / Apache-2.0 |
| [tiny-skia](https://crates.io/crates/tiny-skia) | 0.12.0 | `core/canvas2d/desktop_canvas.rs` | Paints the paths, lines, gradients, patterns, clipping, and compositing of desktop Canvas2D. A port of the CPU rasterizer of Skia, which Chrome uses, and the same version resvg uses, so no extra crate is fetched | BSD-3-Clause |
| [rav1d](https://crates.io/crates/rav1d) | 1.1.0 | `core/avifimage.rs` | AV1 decoding for AVIF (a port of dav1d to Rust). Built with asm off, so it builds without nasm or a C compiler. The HEIF boxes are read by the engine | BSD-2-Clause |
| [icu_segmenter](https://crates.io/crates/icu_segmenter), [icu_provider](https://crates.io/crates/icu_provider), [icu_collections](https://crates.io/crates/icu_collections) | 2.4.0 | `core/component/text.rs` | Word splitting. Splits text written without spaces, such as CJK and Southeast Asian scripts like Thai, with a dictionary, and for CJK picks the split with the smallest sum of word values from the dictionary (cjdict), like Chrome ICU4C. The web uses the browser Intl.Segmenter like the original | Unicode-3.0 |
| [unicode-normalization](https://crates.io/crates/unicode-normalization) | 0.1.26 | `core/component/text.rs` | Converts to NFKC before looking up the CJK dictionary (the same as ICU4C CjkBreakEngine) | MIT / Apache-2.0, Unicode-3.0 |
| [arboard](https://crates.io/crates/arboard) | 3.7.0 | `platform/desktop/textinput.rs` | The system clipboard. Copy, cut, and paste in input fields | MIT / Apache-2.0 |
| [sys-locale](https://crates.io/crates/sys-locale) | 0.3.2 | `misc/localization.rs` | The system preferred language list (the place of the original navigator.languages) | MIT / Apache-2.0 |
| [rustls](https://crates.io/crates/rustls) | 0.23.46 | `web/websocketclient.rs` | Only with the `tls` feature. Sets the cipher provider of the TLS used for ewebsock's wss to ring 0.17.14 | MIT / Apache-2.0 / ISC (ring is Apache-2.0 and ISC) |

**Windows only**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [windows-sys](https://crates.io/crates/windows-sys) | 0.52.0 | `platform/desktop/windowsplatform.rs`, `platform/desktop/systemfont.rs`, `platform/desktop/windowsinputpane.rs`, `platform/desktop.rs`, `platform/audio/threadpriority.rs`, `platform/service/gdkfunctions.rs` | Window subclassing that receives wake from sleep (WM_POWERBROADCAST), SetThreadPriority and MMCSS (AvSetMmThreadCharacteristicsW "Pro Audio") to raise the audio thread like Chrome, whether the primary hand is a finger, the system-ui menu font and whether ClearType is on, the user default language for choosing fallback fonts, the message queue of the touch keyboard thread, the developer tools heap usage (HeapSummary), and opening the emoji window by sending Windows key + '.' with SendInput like Chrome, and opening the DLL of the Xbox PC service at run time. The only features enabled are Win32_Foundation, Win32_Devices_Display, Win32_Globalization, Win32_Graphics_Gdi, Win32_System_LibraryLoader, Win32_System_Memory, Win32_System_Power, Win32_System_Registry, Win32_System_SystemInformation, Win32_System_Threading, Win32_UI_Input_KeyboardAndMouse, Win32_UI_Shell, and Win32_UI_WindowsAndMessaging | MIT / Apache-2.0 |
| [windows](https://crates.io/crates/windows), [windows-core](https://crates.io/crates/windows-core) | 0.62.2 | `platform/desktop/systemfont.rs`, `platform/desktop/windowsinputpane.rs` | Finds the file of a font name with DirectWrite and picks the fallback font for glyphs missing from a font with IDWriteFontFallback. Shows and hides the touch keyboard with the WinRT InputPane tied to the window like Chrome on Windows, and receives the covered area (the same version cpal and gilrs use) | MIT / Apache-2.0 |

**macOS only**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [objc2-core-text](https://crates.io/crates/objc2-core-text), [objc2-core-foundation](https://crates.io/crates/objc2-core-foundation) | 0.3.2, 0.3.2 | `platform/desktop/systemfont.rs`, `platform/desktop/coretextglyph.rs` | Finds the files of font names and the system UI font with CoreText, and picks the fallback font for glyphs missing from a font with CTFontCreateForString | Zlib / Apache-2.0 / MIT |
| [objc2-core-graphics](https://crates.io/crates/objc2-core-graphics) | 0.3.2 | `platform/desktop/coretextglyph.rs` | Draws, with CoreText, the glyphs of color emoji and of fonts with no open decoder (PingFang's hvgl) | Zlib / Apache-2.0 / MIT |
| [objc2-game-controller](https://crates.io/crates/objc2-game-controller), [objc2-core-haptics](https://crates.io/crates/objc2-core-haptics) | 0.3.2, 0.3.2 | `platform/desktop/gamepadhaptics.rs` | Gamepad vibration. gilrs does not drive vibration on Mac, so a CoreHaptics engine is built from the GameController controller haptics and played (only the features in use are enabled) | Zlib / Apache-2.0 / MIT |
| [objc2](https://crates.io/crates/objc2), [objc2-foundation](https://crates.io/crates/objc2-foundation), [block2](https://crates.io/crates/block2) | 0.6.5, 0.3.2, 0.6.2 | `platform/desktop/gamepadhaptics.rs`, `platform/desktop/emojipanel.rs` | Objective-C messages, basic types such as NSArray, the stop and reset handlers (blocks) of the haptics engine, and opening the character palette with NSApp's orderFrontCharacterPalette like Chrome | MIT |

**Linux and other Unix only**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [yeslogic-fontconfig-sys](https://crates.io/crates/yeslogic-fontconfig-sys) | 6.0.1 | `platform/desktop/systemfont.rs` | Picks font names and fallback fonts with fontconfig. The library is not linked at build time and is opened at run time (dlopen) | MIT |
| [x11-dl](https://crates.io/crates/x11-dl), [wayland-client](https://crates.io/crates/wayland-client) | 2.21.0, 0.31.15 | `platform/desktop/linuxplatform.rs`, `platform/desktop/waylandframecallback.rs` | Reads from the display server's input devices whether the primary hand is a finger (X11 XInput, Wayland wl_seat). The occlusion and vertical sync of a Wayland window are watched with wl_surface.frame callbacks, attached as a guest to winit's wl_display (the system backend that uses libwayland). The same version glutin and winit use | MIT |

**Graphics backend crates**

These are used not by the engine but by the crates in `backends/` of the repository. They come along only when the game adds `vanilla-engine-nativegraphics` or a backend crate. (The "Graphics Backends" chapter)

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [objc2-metal](https://crates.io/crates/objc2-metal), [objc2-quartz-core](https://crates.io/crates/objc2-quartz-core) | 0.3.2, 0.3.2 | `backends/metal` | Metal, and the CAMetalLayer attached to the window (macOS) | Zlib / Apache-2.0 / MIT |
| [objc2-app-kit](https://crates.io/crates/objc2-app-kit), [objc2-core-foundation](https://crates.io/crates/objc2-core-foundation), [objc2-core-graphics](https://crates.io/crates/objc2-core-graphics) | 0.3.2, 0.3.2, 0.3.2 | `backends/metal` | Window and screen sizes, color space (macOS) | Zlib / Apache-2.0 / MIT |
| [objc2](https://crates.io/crates/objc2), [objc2-foundation](https://crates.io/crates/objc2-foundation) | 0.6.5, 0.3.2 | `backends/metal` | Objective-C messages and basic types (macOS) | MIT |
| [windows](https://crates.io/crates/windows) | 0.62.2 | `backends/directx12` | DirectX 12 and DXGI (Windows) | MIT / Apache-2.0 |
| [ash](https://crates.io/crates/ash) | 0.38.0 | `backends/vulkan` | Vulkan bindings. The loader is opened at run time (Linux, Windows) | MIT / Apache-2.0 |

The programs that bake shaders (glslang, spirv-cross, dxc) are installed only on development machines and do not ship with the game.

**Web (wasm) only**

| Crate | Version | Used in | What it does | License |
| --- | --- | --- | --- | --- |
| [wasm-bindgen](https://crates.io/crates/wasm-bindgen), [js-sys](https://crates.io/crates/js-sys) | 0.2.130, 0.3.107 | `platform/web.rs` and others | The link between Rust and JavaScript | MIT / Apache-2.0 |
| [web-sys](https://crates.io/crates/web-sys) | 0.3.107 | `platform/web.rs`, `platform/web/`, `platform/audio/web.rs`, `platform/document.rs`, `core/canvas2d/web_canvas.rs`, `web/pane/dompane.rs`, input fields, local storage | Canvas, WebGL2, DOM events, WebAudio, fetch, localStorage, Canvas2D text baking and Canvas2D (Path2D, CanvasGradient, CanvasPattern), html lang and meta, window.alert, confirm, prompt, and HTMLImageElement image decoding | MIT / Apache-2.0 |
| [wasm-bindgen-futures](https://crates.io/crates/wasm-bindgen-futures) | 0.4.80 | `platform/web.rs`, `platform/audio/web.rs` | Turns browser Promises such as fetch, audio decoding, image decoding, and the clipboard into Rust futures (`JsFuture`) to wait on. The async tasks of game code are run not by this crate but by the engine's executor (`core/task.rs`) | MIT / Apache-2.0 |
