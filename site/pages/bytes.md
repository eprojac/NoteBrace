---
title: Files that are not text
description: A program, a picture or any other file that is not text opens as bytes, however large it is. Nothing is written to it.
---
A file that is not text opens as bytes, and so does a text above 512 MB. {{View > Show as Bytes}} shows a text this
way too, and Show as Text goes back. Nothing is written to such a file.

![A PNG picture as bytes: the hexadecimal numbers, the readable letters, and at the right what the bytes at the caret mean.](shot:bytes-hex)

## How the bytes show

The bar over the bytes chooses: **Hex**, **Bits**, the readable **Text** in them, the **Picture** they are, or a
**Map** of the whole file. A click in Text and Map goes to the place in Hex.

The menu View › Bytes also chooses how many bytes stand in a row (8, 16, 32 or as many as fit), whether they are
grouped in blocks of 2, 4 or 8, and whether a block is read with the last byte first.

![The map of the file: each little square is 256 bytes, coloured by what they hold.](shot:bytes-map)

![The readable text inside the file, with the place of each piece.](shot:bytes-text)

## Selecting and copying

- Drag to select; hold Option on a Mac, or Alt and Shift elsewhere, for a rectangle. Shift with the arrow keys works
  too. Two clicks take a block, three a row.
- The panel beside the bytes says what they mean as numbers, characters and dates. A click copies.
- Right-click to copy as text, as Base64, or as an array for C, Rust or Python.

## Finding and going

- {{Find > Find}} finds bytes such as `de ad be ef`, and text. The `01` switch chooses between the two.
- {{Go > Line}} goes to an offset here: `1234`, `0x4D2`, or `+16` from the caret.
- Tab goes from the bytes to the controls around them, Escape goes back.

> [!NOTE]
> While [Hide secrets](secrets.html) is on, files that may hold secrets, and large texts, cannot be shown as bytes.
