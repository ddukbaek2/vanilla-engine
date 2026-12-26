#!/usr/bin/env python3
"""시험의 글꼴 BlockLetters.ttf 를 짓는다. (파이썬 표준 라이브러리만)
- 글자마다 5 x 7 칸의 네모로만 되어 있고 칸 하나가 em 의 8 분의 1 이다. 글자 크기가 8 의 배수면 모든 모서리가 화소의 모서리에 놓인다.
- 글자마다 색 글자의 층(COLR, 글의 색 하나)이 있다. 색 글자는 어느 운영체제에서나 엔진의 래스터라이저가 구워, 글자를 그린 그림을 다른 운영체제의 기준과 견줄 수 있다.
  (색 층이 없으면 맥은 CoreText, 윈도우는 DirectWrite 가 구워 가장자리가 다르다)
- 쓰는 법: makeblockfont.py <나갈 파일>
"""
import struct
import sys

CELL = 128
EM = CELL * 8
PATTERNS = {
    "A": "01110 10001 10001 11111 10001 10001 10001",
    "B": "11110 10001 10001 11110 10001 10001 11110",
    "C": "01110 10001 10000 10000 10000 10001 01110",
    "D": "11110 10001 10001 10001 10001 10001 11110",
    "E": "11111 10000 10000 11110 10000 10000 11111",
    "G": "01110 10001 10000 10111 10001 10001 01110",
    "I": "01110 00100 00100 00100 00100 00100 01110",
    "K": "10001 10010 10100 11000 10100 10010 10001",
    "L": "10000 10000 10000 10000 10000 10000 11111",
    "N": "10001 11001 10101 10101 10011 10001 10001",
    "O": "01110 10001 10001 10001 10001 10001 01110",
    "R": "11110 10001 10001 11110 10100 10010 10001",
    "S": "01111 10000 10000 01110 00001 00001 11110",
    "T": "11111 00100 00100 00100 00100 00100 00100",
    "U": "10001 10001 10001 10001 10001 10001 01110",
    "V": "10001 10001 10001 10001 10001 01010 00100",
    "0": "01110 10001 10011 10101 11001 10001 01110",
    "4": "00010 00110 01010 10010 11111 00010 00010",
    ".": "00000 00000 00000 00000 00000 00000 00100",
    "&": "01100 10010 10100 01000 10101 10010 01101",
}


def build_glyph(pattern):
    """가로로 이어진 칸마다 네모 하나."""
    rectangles = []
    for row, line in enumerate(pattern.split()):
        column = 0
        while column < 5:
            if line[column] == "0":
                column += 1
                continue
            start = column
            while column < 5 and line[column] == "1":
                column += 1
            bottom = (6 - row) * CELL
            rectangles.append((start * CELL, bottom, column * CELL, bottom + CELL))
    points = [point for left, bottom, right, top in rectangles for point in ((left, bottom), (left, top), (right, top), (right, bottom))]
    bounds = (min(p[0] for p in points), min(p[1] for p in points), max(p[0] for p in points), max(p[1] for p in points))
    data = struct.pack(">hhhhh", len(rectangles), *bounds)
    data += b"".join(struct.pack(">H", index * 4 + 3) for index in range(len(rectangles)))
    data += struct.pack(">H", 0) + b"\x01" * len(points)
    for axis in (0, 1):
        previous = 0
        for point in points:
            data += struct.pack(">h", point[axis] - previous)
            previous = point[axis]
    return data + b"\0" * (-len(data) % 4), bounds, len(points), len(rectangles)


def main():
    letters = sorted(PATTERNS)
    letter_glyphs = [build_glyph(PATTERNS[letter]) for letter in letters]
    # 뒤의 반은 색 층의 글자다. (모양은 같다)
    glyphs = [build_glyph("11111 10001 10001 10001 10001 10001 11111"), (b"", (0, 0, 0, 0), 0, 0)] + letter_glyphs + letter_glyphs
    glyph_table, locations = b"", [0]
    for glyph in glyphs:
        glyph_table += glyph[0]
        locations.append(len(glyph_table))
    characters = {32: 1, **{ord(letter): index + 2 for index, letter in enumerate(letters)}}
    codes = sorted(characters)
    segment_count = len(codes) + 1
    search_range = 2 * 2 ** (segment_count.bit_length() - 1)
    character_map = struct.pack(">HHHHHHH", 4, 16 + 8 * segment_count, 0, segment_count * 2, search_range, (segment_count).bit_length() - 1, segment_count * 2 - search_range)
    character_map += b"".join(struct.pack(">H", code) for code in codes + [0xFFFF]) + b"\0\0"
    character_map += b"".join(struct.pack(">H", code) for code in codes + [0xFFFF])
    character_map += b"".join(struct.pack(">H", (characters[code] - code) & 0xFFFF) for code in codes) + struct.pack(">H", 1)
    character_map += b"\0\0" * segment_count
    names = {1: "Block Letters", 2: "Regular", 3: "Block Letters 1", 4: "Block Letters", 5: "Version 1.0", 6: "BlockLetters-Regular"}
    name_records, name_data = b"", b""
    for number, text in names.items():
        encoded = text.encode("utf-16-be")
        name_records += struct.pack(">HHHHHH", 3, 1, 0x409, number, len(encoded), len(name_data))
        name_data += encoded
    ascent, descent = 7 * CELL, CELL
    maximum_points = max(glyph[2] for glyph in glyphs)
    maximum_contours = max(glyph[3] for glyph in glyphs)
    count = len(letters)
    base_records = b"".join(struct.pack(">HHH", index + 2, index, 1) for index in range(count))
    layer_records = b"".join(struct.pack(">HH", index + 2 + count, 0xFFFF) for index in range(count))
    tables = {
        b"COLR": struct.pack(">HHIIH", 0, count, 14, 14 + len(base_records), count) + base_records + layer_records,
        b"CPAL": struct.pack(">HHHHIH", 0, 1, 1, 1, 14, 0) + bytes([255, 255, 255, 255]),
        b"OS/2": struct.pack(">HhHHHhhhhhhhhhhh10sIIII4sHHHhhhHHIIhhHHH", 4, 6 * CELL, 400, 5, 0, 512, 512, 0, 128, 512, 512, 0, 512, 128, 384, 0, b"\0" * 10, 1, 0, 0, 0, b"TEST", 0x40, codes[0], codes[-1], ascent, -descent, 0, ascent, descent, 1, 0, 5 * CELL, 7 * CELL, 0, 32, 1),
        b"cmap": struct.pack(">HHHHI", 0, 1, 3, 1, 12) + character_map,
        b"glyf": glyph_table,
        b"head": struct.pack(">IIIIHHqqhhhhHHhhh", 0x00010000, 0x00010000, 0, 0x5F0F3CF5, 0b1011, EM, 0, 0, 0, 0, 5 * CELL, 7 * CELL, 0, 8, 2, 1, 0),
        b"hhea": struct.pack(">IhhhHhhhhhhhhhhhH", 0x00010000, ascent, -descent, 0, 6 * CELL, 0, 0, 5 * CELL, 1, 0, 0, 0, 0, 0, 0, 0, len(glyphs)),
        b"hmtx": b"".join(struct.pack(">Hh", 6 * CELL, glyph[1][0]) for glyph in glyphs),
        b"loca": b"".join(struct.pack(">I", location) for location in locations),
        b"maxp": struct.pack(">IHHHHHHHHHHHHHH", 0x00010000, len(glyphs), maximum_points, maximum_contours, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0),
        b"name": struct.pack(">HHH", 0, len(names), 6 + 12 * len(names)) + name_records + name_data,
        b"post": struct.pack(">IIhhIIIII", 0x00030000, 0, -64, 32, 1, 0, 0, 0, 0),
    }
    checksum = lambda data: sum(struct.unpack(f">{(len(data) + 3) // 4}I", data + b"\0" * (-len(data) % 4))) & 0xFFFFFFFF
    power = 2 ** (len(tables).bit_length() - 1)
    header = struct.pack(">IHHHH", 0x00010000, len(tables), power * 16, len(tables).bit_length() - 1, (len(tables) - power) * 16)
    offset, directory, body = 12 + 16 * len(tables), b"", b""
    for tag in sorted(tables):
        data = tables[tag]
        directory += tag + struct.pack(">III", checksum(data), offset + len(body), len(data))
        body += data + b"\0" * (-len(data) % 4)
    font = bytearray(header + directory + body)
    head_offset = struct.unpack(">I", directory[sorted(tables).index(b"head") * 16 + 8:][:4])[0]
    struct.pack_into(">I", font, head_offset + 8, (0xB1B0AFBA - checksum(bytes(font))) & 0xFFFFFFFF)
    with open(sys.argv[1], "wb") as file:
        file.write(font)


main()
