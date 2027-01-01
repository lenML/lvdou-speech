"""把 pypinyin 的词典编译成紧凑拼音表 models/g2p.bin。

表里有两部分：
  1. 单字默认读音（GB2312 全部汉字，加上 pypinyin 词组里出现过的字，共约 7100 个）
  2. 二字词里的多音字规则：某个字在某个邻字旁边应该读什么（约 3800 条）

用法：python scripts/build_g2p.py
依赖：pypinyin 0.56.0（仅生成表时需要）
"""
from __future__ import annotations

import struct
from collections import defaultdict
from pathlib import Path

from pypinyin import pinyin_dict, phrases_dict

MAGIC = b"LVP1"
VERSION = 1
CJK_LO, CJK_HI = 0x4E00, 0x9FFF       # 基本区正好 16 位
YI, BU = 0x4E00, 0x4E0D              # 一、不 的变调单独处理，不进规则
# pypinyin 把“地”按本字放在第一位，但句子里“……地 + 动词”的助词用法更常见，
# 把默认读音改成轻声，读 dì 的词交给下面的邻字规则
DEFAULT = {0x5730: ("de", 5)}

# pypinyin 用带调符号写读音，这里统一换成数字声调 + ASCII
_TONE = {
    "ā": ("a", 1), "á": ("a", 2), "ǎ": ("a", 3), "à": ("a", 4),
    "ē": ("e", 1), "é": ("e", 2), "ě": ("e", 3), "è": ("e", 4),
    "ī": ("i", 1), "í": ("i", 2), "ǐ": ("i", 3), "ì": ("i", 4),
    "ō": ("o", 1), "ó": ("o", 2), "ǒ": ("o", 3), "ò": ("o", 4),
    "ū": ("u", 1), "ú": ("u", 2), "ǔ": ("u", 3), "ù": ("u", 4),
    "ǖ": ("v", 1), "ǘ": ("v", 2), "ǚ": ("v", 3), "ǜ": ("v", 4),
    "ü": ("v", 0), "ń": ("n", 2), "ň": ("n", 3), "ǹ": ("n", 4),
    "ḿ": ("m", 2), "ê": ("e", 0),
}


def parse(reading: str) -> tuple[str, int]:
    """带调拼音 -> (无调拼音, 声调)。"""
    base, tone = [], 0
    for ch in reading:
        if ch in _TONE:
            b, t = _TONE[ch]
            base.append(b)
            tone = tone or t
        else:
            base.append(ch)
    return "".join(base), tone or 5


def gb2312_chars() -> list[int]:
    out = []
    for hi in range(0xB0, 0xF8):
        for lo in range(0xA1, 0xFF):
            try:
                out.append(ord(bytes([hi, lo]).decode("gb2312")))
            except UnicodeDecodeError:
                pass
    return out


class BitWriter:
    """MSB 优先，和网页里的 BitReader 对应。"""

    def __init__(self):
        self.buf = bytearray()
        self.acc = 0
        self.n = 0

    def write(self, value: int, bits: int):
        assert 0 <= value < (1 << bits), (value, bits)
        for i in range(bits - 1, -1, -1):
            self.acc = (self.acc << 1) | ((value >> i) & 1)
            self.n += 1
            if self.n == 8:
                self.buf.append(self.acc)
                self.acc = 0
                self.n = 0

    def bytes(self) -> bytes:
        if self.n:
            self.buf.append(self.acc << (8 - self.n))
            self.acc = 0
            self.n = 0
        return bytes(self.buf)


def collect():
    D = pinyin_dict.pinyin_dict
    P = phrases_dict.phrases_dict

    chars = sorted({cp for cp in gb2312_chars()} | {ord(c) for w in P for c in w})
    chars = [cp for cp in chars if cp in D and CJK_LO <= cp <= CJK_HI]
    rank = {cp: i for i, cp in enumerate(chars)}

    base = {cp: DEFAULT.get(cp) or parse(D[cp].split(",")[0]) for cp in chars}

    # 同一条邻字规则被不同词给出不同读音时（只有几例），整条丢掉
    seen: dict[tuple[int, int, int], set[tuple[str, int]]] = defaultdict(set)
    for word, py in P.items():
        if len(word) != 2 or not all(ord(c) in rank for c in word):
            continue
        for i, ch in enumerate(word):
            cp = ord(ch)
            if cp in (YI, BU) or len(D[cp].split(",")) < 2:
                continue
            want = parse(py[i][0])
            if want != base[cp]:
                seen[(cp, 1 - i, ord(word[1 - i]))].add(want)

    rules: dict[tuple[int, int, int], tuple[str, int]] = {}
    for key, want in seen.items():
        if len(want) == 1:
            rules[key] = next(iter(want))

    # 音节表要包含规则里出现的读音（比如轻声的“个”）
    syls = sorted({b for b, _ in base.values()} | {b for b, _ in rules.values()})
    syl_id = {s: i for i, s in enumerate(syls)}
    return chars, rank, base, rules, syls, syl_id


def encode(chars, rank, base, rules, syls, syl_id) -> bytes:
    n_base, n_chars = len(syls), len(chars)
    by_char: dict[int, list] = defaultdict(list)
    for (cp, j, nb), want in rules.items():
        by_char[cp].append((j, nb, want))
    n_poly = len(by_char)
    n_rules = len(rules)
    rbits = max(1, (n_base * 5 - 1).bit_length())
    assert n_chars <= 8191 and max(len(v) for v in by_char.values()) < 4096

    head = MAGIC + struct.pack("<BBHHHHH", VERSION, 0, n_base, n_chars, n_poly, n_rules, rbits)

    s1 = bytearray()
    for s in syls:
        s1.append(len(s))
        s1 += s.encode("ascii")

    n_cjk = CJK_HI - CJK_LO + 1
    s2 = bytearray((n_cjk + 7) // 8)
    for cp in chars:
        i = cp - CJK_LO
        s2[i >> 3] |= 1 << (7 - (i & 7))

    w3 = BitWriter()
    for cp in chars:
        b, t = base[cp]
        w3.write(syl_id[b] * 5 + t - 1, rbits)
    s3 = w3.bytes()

    w4 = BitWriter()
    prev = 0
    for cp in sorted(by_char, key=lambda c: rank[c]):
        r = rank[cp]
        w4.write(r - prev, 13)
        prev = r
        items = sorted(by_char[cp])
        w4.write(len(items), 12)
        for j, nb, (b, t) in items:
            w4.write(((nb - CJK_LO) << 1) | j, 16)
            w4.write(syl_id[b] * 5 + t - 1, rbits)
    s4 = w4.bytes()

    return head + bytes(s1) + bytes(s2) + s3 + s4


def main():
    chars, rank, base, rules, syls, syl_id = collect()
    data = encode(chars, rank, base, rules, syls, syl_id)
    out = Path(__file__).resolve().parent.parent / "models/g2p.bin"
    out.write_bytes(data)
    print(f"{out.name}: {len(data)} 字节；{len(chars)} 字，{len(syls)} 个无调音节，"
          f"{len({c for c, _, _ in rules})} 个多音字，{len(rules)} 条邻字规则")


if __name__ == "__main__":
    main()
