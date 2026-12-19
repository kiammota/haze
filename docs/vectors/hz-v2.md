# HZ v2 Golden Vectors

## Overview

These vectors are normative encoding examples. Golden test files SHALL include an empty project,
one complete pattern and one complete automation.

## VarInt

| Value | Hexadecimal |
|---:|---|
| 0 | `00` |
| 127 | `7f` |
| 128 | `80 01` |
| 300 | `ac 02` |

## ZigZag

| i64 | VarInt |
|---:|---|
| 0 | `00` |
| -1 | `01` |
| 1 | `02` |
| -2 | `03` |
| 2 | `04` |
| -9223372036854775808 | `ff ff ff ff ff ff ff ff ff 01` |

## Little-endian integers

- u16 `0x1234`: `34 12`
- u32 `0x12345678`: `78 56 34 12`
- u64 `0x123456789abcdef0`: `f0 de bc 9a 78 56 34 12`

## Complete notes cache

The following pattern has number `7`, name `Lead`, and one note:

```text
position=120
length=480
channel=2
key=64
fine_pitch=5
release=6
pan=128
velocity=200
mod_x=32
mod_y=64
flags=0x1234
group=3
reserved14=0xabcd
repeat=1
```

Hexadecimal:

```text
48 5a 4e 4f 54 45 53 31
01
07 00
04
4c 65 61 64
01
f0 03
c0 07
04
80 01
05 06 80 c8 20 40
34 12
03
cd ab
01
```

The note position is `120`; ZigZag of `120` is `240`, encoded `f0 03`.

## Complete automation cache

The following automation has channel `3`, target `[0x01020304]`, and one point:

```text
beat=1.5
value=-0.25
tension=0.5
mode=2
flag=1
```

Hexadecimal:

```text
48 5a 41 55 54 4f 30 31
01
03 00
01
04 03 02 01
01
00 00 00 00 00 00 f8 3f
00 00 00 00 00 00 d0 bf
00 00 00 3f
02
01
```

## Invalid vectors

Implementations SHALL reject:

- `80 00`;
- `ff ff ff ff ff ff ff ff ff 02`;
- a VarInt exceeding 10 bytes;
- a count greater than available bytes;
- note name bytes that are invalid UTF-8;
- automation or note bytes after the declared count;
- duplicate pattern numbers;
- NaN or infinity where an f32/f64 is declared;
- a cache chunk whose `source_sha256` differs from `project.hzm`;
- a ZIP entry name containing `..`, `\`, an absolute path or a control character.
