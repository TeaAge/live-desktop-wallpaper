# Windmill in Pure Machine Code

A terminal simulation of the **Windmill problem** (IMO 2011, Problem 2), written directly in
x86-64 machine code. There is **no assembler, no compiler and no linker**: every byte of the
executable ELF file was encoded by hand, including the ELF header, opcodes, addresses and
jump offsets.

![Screenshot](windmuehle.png)

## The Problem

Let 𝒮 be a finite set of at least two points in the plane, no three of which lie on a
line. A line ℓ passes through exactly one point P ∈ 𝒮 and rotates clockwise around P until
it hits another point Q ∈ 𝒮. Then Q becomes the new pivot, and so on.
**To show:** P and ℓ can be chosen so that every point becomes the pivot infinitely often.

Core of the proof: the number of points on each side of the line stays unchanged.
If one starts balanced (here 4 : 4), the line passes through every point with each half
turn.

## What the Simulation Shows

- **red**: current pivot
- **yellow**: a point the line is just hitting
- **cyan / green**: the two sides of the line. The status line counts them, and the count
  always stays 4 : 4.
- **Visits**: how often each point has been the pivot so far

## Running

Requires Linux on x86-64:

```sh
chmod +x windmuehle
./windmuehle
```

The program runs for 50 pivot changes (about 16 s) and then exits.

## Rebuilding from the Hex Source

`windmuehle.hex` is the actual source code: hex bytes, everything after `#` is a comment.
Each instruction is listed with its offset. The conversion only turns the hex digits into
bytes; nothing is translated:

```sh
python3 -c "import sys;t=open('windmuehle.hex').read();open('windmuehle','wb').write(bytes.fromhex(''.join(l.split('#')[0] for l in t.splitlines())))"
```

## Layout (1598 bytes)

| Offset  | Contents |
|---------|----------|
| `0x000` | ELF header (64 B) and program header (56 B), one RWX segment starting at `0x400000` |
| `0x078` | Coordinates of the 9 points, `timespec` for `nanosleep` (40 ms) |
| `0x0D0` | Texts (UTF-8 and ANSI color codes) |
| `0x1C8` | Code: main loop, number output, frame, image construction |

Everything is computed with integers, without floating point and without trigonometric
functions:

- **Next pivot:** the sign of the cross product `D × (Q−P)` determines the side. With
  `B × w < 0` the program detects which point the line reaches first.
- **Animation:** the intermediate directions are `(8−k)·D + k·B`. Because the rotation angle
  is below 180°, this direction turns uniformly in one direction.
- **Drawing the line:** a cell belongs to the line if `4·(F × (c−P))² < |F|²` holds, i.e.
  if its distance is less than 0.5.

## Customizing

- **Number of steps:** the byte `32` in the line `@44` (`REMAIN = 50`)
- **Speed:** `tv_nsec` in the timespec at `0x0C0`
- **Points:** the arrays at `0x078` (X) and `0x09C` (Y). No three points may lie on a
  line, and the starting point (index 5) needs a horizontal line with 4 points above it and
  4 below it.

`programm.hex` is also included: a small "Hello World" with a digit loop
(241 bytes), likewise encoded by hand.
