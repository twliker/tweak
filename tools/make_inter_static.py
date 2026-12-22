"""InterVariable.ttf에서 굵기별 고정 글꼴을 만든다 (gpui는 앱에 넣은 가변 글꼴의 굵기를 고르지 못한다).

    python tools/make_inter_static.py <InterVariable.ttf> assets/fonts

외부 패키지 없이 glyf 외곽선과 글자 폭에 gvar 변화량을 더한다. 광학 크기(opsz)는 기본값(14)이다.
글자 간격 보정(GPOS)은 보통 굵기 값을 그대로 쓴다.
"""
import struct
import sys
from pathlib import Path

FAMILY = "TWeak Inter"
WEIGHTS = {"Regular": 400, "SemiBold": 600, "Bold": 700}
DROP = {b"gvar", b"HVAR", b"MVAR", b"avar", b"fvar", b"STAT", b"cvar", b"DSIG"}
U16 = lambda b, o: struct.unpack_from(">H", b, o)[0]
I16 = lambda b, o: struct.unpack_from(">h", b, o)[0]
U32 = lambda b, o: struct.unpack_from(">I", b, o)[0]
F2 = lambda b, o: I16(b, o) / 16384


def read_tables(data):
    tables = {}
    for i in range(U16(data, 4)):
        tag, _, off, size = struct.unpack_from(">4sIII", data, 12 + 16 * i)
        tables[tag] = data[off:off + size]
    return tables


def normalize(tables, weight):
    fvar = tables[b"fvar"]
    start, count, size = U16(fvar, 4), U16(fvar, 8), U16(fvar, 10)
    coords = []
    for i in range(count):
        tag, lo, mid, hi = struct.unpack_from(">4siii", fvar, start + i * size)
        value = weight * 65536 if tag == b"wght" else mid
        span = (hi - mid) if value > mid else (mid - lo)
        coords.append((value - mid) / span if span else 0.0)
    avar = tables.get(b"avar")
    if avar:
        pos = 8
        for i in range(count):
            n = U16(avar, pos)
            pairs = [(F2(avar, pos + 2 + 4 * k), F2(avar, pos + 4 + 4 * k)) for k in range(n)]
            pos += 2 + 4 * n
            for (a, x), (b, y) in zip(pairs, pairs[1:]):
                if a <= coords[i] <= b and b > a:
                    coords[i] = x + (y - x) * (coords[i] - a) / (b - a)
                    break
    return coords


def packed_points(b, p):
    n = b[p]
    p += 1
    if n == 0:
        return None, p
    if n & 0x80:
        n = (n & 0x7F) << 8 | b[p]
        p += 1
    out, last = [], 0
    while len(out) < n:
        c = b[p]
        p += 1
        for _ in range((c & 0x7F) + 1):
            if c & 0x80:
                last += U16(b, p)
                p += 2
            else:
                last += b[p]
                p += 1
            out.append(last)
    return out, p


def packed_deltas(b, p, n):
    out = []
    while len(out) < n:
        c = b[p]
        p += 1
        k = (c & 0x3F) + 1
        if c & 0x80:
            out += [0] * k
        elif c & 0x40:
            out += struct.unpack_from(f">{k}h", b, p)
            p += 2 * k
        else:
            out += struct.unpack_from(f">{k}b", b, p)
            p += k
    return out, p


def infer(points, deltas, ends):
    """기준점만 움직인 윤곽의 나머지 점 (IUP)"""
    start = 0
    for end in ends:
        idx = range(start, end + 1)
        known = [i for i in idx if deltas[i] is not None]
        if known:
            for at, a in enumerate(known):
                b = known[(at + 1) % len(known)]
                i = a
                while True:
                    i = i + 1 if i < end else start
                    if i == b or i == a:
                        break
                    moved = []
                    for axis in (0, 1):
                        ca, cb, c = points[a][axis], points[b][axis], points[i][axis]
                        da, db = deltas[a][axis], deltas[b][axis]
                        if ca > cb:
                            ca, cb, da, db = cb, ca, db, da
                        if ca == cb:
                            moved.append(da if da == db else 0)
                        elif c <= ca:
                            moved.append(da)
                        elif c >= cb:
                            moved.append(db)
                        else:
                            moved.append(da + (db - da) * (c - ca) / (cb - ca))
                    deltas[i] = tuple(moved)
        start = end + 1
    return [d or (0, 0) for d in deltas]


def glyph_deltas(gvar, gid, coords, points, ends):
    axes, shared_n = U16(gvar, 4), U16(gvar, 6)
    shared, flags, base = U32(gvar, 8), U16(gvar, 14), U32(gvar, 16)
    at = (lambda i: U32(gvar, 20 + 4 * i)) if flags & 1 else (lambda i: 2 * U16(gvar, 20 + 2 * i))
    total = [[0.0, 0.0] for _ in points]
    lo, hi = base + at(gid), base + at(gid + 1)
    if lo == hi:
        return total
    count, data = U16(gvar, lo), lo + U16(gvar, lo + 2)
    common = None
    if count & 0x8000:
        common, data = packed_points(gvar, data)
    p = lo + 4
    for _ in range(count & 0xFFF):
        size, index = U16(gvar, p), U16(gvar, p + 2)
        p += 4

        def tup(o):
            return [F2(gvar, o + 2 * i) for i in range(axes)]

        if index & 0x8000:
            peak = tup(p)
            p += 2 * axes
        else:
            peak = tup(shared + 2 * axes * (index & 0xFFF))
        lows = highs = None
        if index & 0x4000:
            lows, highs = tup(p), tup(p + 2 * axes)
            p += 4 * axes
        scale = 1.0
        for i, peak_i in enumerate(peak):
            v = coords[i]
            if peak_i == 0 or v == peak_i:
                continue
            low = lows[i] if lows else min(0, peak_i)
            high = highs[i] if highs else max(0, peak_i)
            if v <= low or v >= high:
                scale = 0.0
                break
            scale *= (v - low) / (peak_i - low) if v < peak_i else (high - v) / (high - peak_i)
        if scale:
            q, own = data, common
            if index & 0x2000:
                own, q = packed_points(gvar, q)
            which = range(len(points)) if own is None else own
            xs, q = packed_deltas(gvar, q, len(which))
            ys, q = packed_deltas(gvar, q, len(which))
            deltas = [None] * len(points)
            for i, x, y in zip(which, xs, ys):
                deltas[i] = (x, y)
            if own is not None:
                deltas = infer(points, deltas, ends)
            for t, d in zip(total, deltas):
                t[0] += d[0] * scale
                t[1] += d[1] * scale
        data += size
    return total


def parse_simple(g, contours):
    ends = [U16(g, 10 + 2 * i) for i in range(contours)]
    p = 10 + 2 * contours
    p += 2 + U16(g, p)
    n = ends[-1] + 1
    flags = []
    while len(flags) < n:
        f = g[p]
        p += 1
        flags.append(f)
        if f & 8:
            flags += [f] * g[p]
            p += 1
    axes = []
    for short, same in ((2, 16), (4, 32)):
        v, out = 0, []
        for f in flags:
            if f & short:
                v += g[p] if f & same else -g[p]
                p += 1
            elif not f & same:
                v += I16(g, p)
                p += 2
            out.append(v)
        axes.append(out)
    return ends, [f & 0x41 for f in flags], list(zip(*axes))


def build_simple(ends, on, points, box):
    out = struct.pack(">5h", len(ends), *box) + b"".join(struct.pack(">H", e) for e in ends) + b"\0\0"
    flags, coords, last = [], [b"", b""], (0, 0)
    for f, pt in zip(on, points):
        for axis, (short, same) in enumerate(((2, 16), (4, 32))):
            d = pt[axis] - last[axis]
            if d == 0:
                f |= same
            elif -256 < d < 256:
                f |= short | (same if d > 0 else 0)
                coords[axis] += bytes([abs(d)])
            else:
                coords[axis] += struct.pack(">h", d)
        flags.append(f)
        last = pt
    return out + bytes(flags) + coords[0] + coords[1]


def parse_composite(g):
    """[(플래그, 글리프, dx, dy, 변환 바이트)]"""
    parts, p = [], 10
    while True:
        f, gid = U16(g, p), U16(g, p + 2)
        p += 4
        if f & 1:
            dx, dy = I16(g, p), I16(g, p + 2)
            p += 4
        else:
            dx, dy = struct.unpack_from(">bb", g, p)
            p += 2
        assert f & 2, "점 맞춤 합성은 지원하지 않는다"
        size = 2 if f & 8 else 4 if f & 0x40 else 8 if f & 0x80 else 0
        parts.append((f, gid, dx, dy, g[p:p + size]))
        p += size
        if not f & 0x20:
            return parts


def round_half(v):
    return int(v + 0.5) if v >= 0 else -int(-v + 0.5)


def box_of(points):
    if not points:
        return (0, 0, 0, 0)
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    return tuple(map(round_half, (min(xs), min(ys), max(xs), max(ys))))


def names(table, style):
    regular_like = style in ("Regular", "Bold")
    want = {
        1: FAMILY if regular_like else f"{FAMILY} {style}",
        2: style if regular_like else "Regular",
        3: f"{FAMILY} {style}",
        4: f"{FAMILY} {style}",
        6: f"TWeakInter-{style}",
        16: FAMILY,
        17: style,
    }
    count, base = U16(table, 2), U16(table, 4)
    for i in range(count):
        plat, _, lang, name, size, off = struct.unpack_from(">6H", table, 6 + 12 * i)
        if plat == 3 and lang == 0x409 and name not in want and name < 25:
            want[name] = table[base + off:base + off + size].decode("utf-16-be")
    records, text = b"", b""
    for key in sorted(want):
        value = want[key].encode("utf-16-be")
        records += struct.pack(">6H", 3, 1, 0x409, key, len(value), len(text))
        text += value
    return struct.pack(">3H", 0, len(want), 6 + len(records)) + records + text


def checksum(b):
    b = b + b"\0" * (-len(b) % 4)
    return sum(struct.unpack(f">{len(b) // 4}I", b)) & 0xFFFFFFFF


def write(tables):
    tags = sorted(tables)
    n = len(tags)
    power = n.bit_length() - 1
    out = struct.pack(">IHHHH", 0x10000, n, 16 << power, power, n * 16 - (16 << power))
    body, off = b"", 12 + 16 * n
    for tag in tags:
        t = tables[tag]
        out += struct.pack(">4sIII", tag, checksum(t), off + len(body), len(t))
        body += t + b"\0" * (-len(t) % 4)
    font = bytearray(out + body)
    head = 12 + 16 * tags.index(b"head")
    at = U32(font, head + 8) + 8
    struct.pack_into(">I", font, at, (0xB1B0AFBA - checksum(bytes(font))) & 0xFFFFFFFF)
    return bytes(font)


def instance(source, style, weight):
    tables = dict(source)
    coords = normalize(tables, weight)
    count = U16(tables[b"maxp"], 4)
    head, hhea = bytearray(tables[b"head"]), bytearray(tables[b"hhea"])
    long_loca = U16(head, 50)
    loca = [U32(tables[b"loca"], 4 * i) if long_loca else 2 * U16(tables[b"loca"], 2 * i) for i in range(count + 1)]
    glyf, hmtx, gvar, metrics = tables[b"glyf"], tables[b"hmtx"], tables[b"gvar"], U16(hhea, 34)

    def metric(i):
        if i < metrics:
            return U16(hmtx, 4 * i), I16(hmtx, 4 * i + 2)
        return U16(hmtx, 4 * (metrics - 1)), I16(hmtx, 4 * metrics + 2 * (i - metrics))

    built, outline, advances = [None] * count, [[] for _ in range(count)], []
    composites = {}
    for gid in range(count):
        g = glyf[loca[gid]:loca[gid + 1]]
        advance, lsb = metric(gid)
        contours = I16(g, 0) if g else 0
        x_min = I16(g, 2) if g else 0
        phantom = [(x_min - lsb, 0), (x_min - lsb + advance, 0), (0, 0), (0, 0)]
        if contours > 0:
            ends, on, points = parse_simple(g, contours)
        elif contours < 0:
            parts = parse_composite(g)
            ends, points = [], [(p[2], p[3]) for p in parts]
        else:
            ends, points = [], []
        n = len(points)
        # 합성 글리프와 가상 점은 점마다 따로 움직인다(윤곽 하나가 점 하나).
        deltas = glyph_deltas(gvar, gid, coords, points + phantom, ends + list(range(len(ends) and n, n + 4)))
        moved = [(round_half(p[0] + d[0]), round_half(p[1] + d[1])) for p, d in zip(points + phantom, deltas)]
        left, right = moved[n][0], moved[n + 1][0]
        advances.append((max(0, right - left), left))
        if contours > 0:
            outline[gid] = [(x - left, y) for x, y in moved[:n]]
            built[gid] = build_simple(ends, on, outline[gid], box_of(outline[gid]))
        elif contours < 0:
            composites[gid] = [(f, c, x, y, t) for (f, c, _, _, t), (x, y) in zip(parts, moved)]
        else:
            built[gid] = b""

    def resolve(gid):
        if gid not in composites or built[gid] is not None:
            return outline[gid]
        data, all_points, parts = b"", [], composites[gid]
        for f, child, x, y, t in parts:
            v = [F2(t, i) for i in range(0, len(t), 2)]
            a, b, c, d = {0: (1, 0, 0, 1), 1: (v + [0])[:1] + [0, 0] + (v + [0])[:1], 2: [v[0], 0, 0, v[1]] if len(v) == 2 else None, 4: v}[len(v)]
            all_points += [(px * a + py * c + x, px * b + py * d + y) for px, py in resolve(child)]
            data += struct.pack(">HHhh", (f | 1) & ~0x100, child, x, y) + t
        outline[gid] = all_points
        built[gid] = struct.pack(">5h", -1, *box_of(all_points)) + data
        return all_points

    new_glyf, new_loca, new_hmtx, boxes = b"", [0], b"", []
    chunks = []
    size = 0
    for gid in range(count):
        points = resolve(gid)
        data = built[gid]
        data += b"\0" * (-len(data) % 4)
        chunks.append(data)
        size += len(data)
        new_loca.append(size)
        box = box_of(points)
        if points:
            boxes.append(box)
        new_hmtx += struct.pack(">Hh", advances[gid][0], box[0])
    new_glyf = b"".join(chunks)
    struct.pack_into(">4h", head, 36, min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes))
    struct.pack_into(">H", head, 44, 1 if style == "Bold" else 0)
    struct.pack_into(">H", head, 50, 1)
    struct.pack_into(">I", head, 8, 0)
    struct.pack_into(">H", hhea, 10, max(a for a, _ in advances))
    struct.pack_into(">H", hhea, 34, count)
    os2 = bytearray(tables[b"OS/2"])
    struct.pack_into(">H", os2, 4, weight)
    selection = U16(os2, 62) & ~0x61 | {"Regular": 0x40, "Bold": 0x20}.get(style, 0)
    struct.pack_into(">H", os2, 62, selection)
    tables.update({
        b"glyf": new_glyf, b"loca": struct.pack(f">{count + 1}I", *new_loca), b"hmtx": new_hmtx,
        b"head": bytes(head), b"hhea": bytes(hhea), b"OS/2": bytes(os2), b"name": names(tables[b"name"], style),
    })
    return write({k: v for k, v in tables.items() if k not in DROP})


def medium_of(regular):
    """보통 굵기 모양에 굵기 값만 500인 글꼴.

    기존 앱은 Inter 500을 받지 않아 영문 500을 보통 굵기로, 한글 500은 Noto Sans KR 500으로 그렸다.
    한글 대체 글꼴의 굵기는 고른 글꼴의 굵기 값을 따르므로, 이 글꼴이 있어야 한글만 500이 된다.
    """
    tables = read_tables(regular)
    head, os2 = bytearray(tables[b"head"]), bytearray(tables[b"OS/2"])
    struct.pack_into(">I", head, 8, 0)
    struct.pack_into(">H", os2, 4, 500)
    struct.pack_into(">H", os2, 62, U16(os2, 62) & ~0x61)
    tables.update({b"head": bytes(head), b"OS/2": bytes(os2), b"name": names(tables[b"name"], "Medium")})
    return write(tables)


def main():
    source, out = read_tables(Path(sys.argv[1]).read_bytes()), Path(sys.argv[2])
    for style, weight in WEIGHTS.items():
        data = instance(source, style, weight)
        (out / f"TWeakInter-{style}.ttf").write_bytes(data)
        print(style, len(data))
    (out / "TWeakInter-Medium.ttf").write_bytes(medium_of((out / "TWeakInter-Regular.ttf").read_bytes()))


main()
