# GEOMETRY

[All nodes](README.md)

## TRANSFORM

Moves, scales and turns the image on a canvas of its own size, around its center. What leaves the canvas is cut off, and what comes in is black. To keep everything, use ROTATE or RESAMPLE.

- Console name: `transform`
- In: image, mask (optional, where the node works)
- Out: image, with the channels of its input
- Search words: geometry move translate offset shift scale zoom rotate turn position

| Parameter | Values |
| --- | --- |
| x | -1.000 to 1.000, default 0.000 |
| y | -1.000 to 1.000, default 0.000 |
| scale | 0.050 to 8.000, default 1.000 |
| angle | -180.00 to 180.00, default 0.00 |
| sampling | Lanczos / Bicubic / Bilinear / Nearest / Area; default lanczos |

## CROP

Cuts the image to a rectangle, of any shape or with a ratio of width to height.

- Console name: `crop`
- In: image
- Out: image, with the channels of its input
- Search words: geometry frame trim aspect ratio square

| Parameter | Values |
| --- | --- |
| left | 0.0000 to 1.0000, default 0.0000 |
| top | 0.0000 to 1.0000, default 0.0000 |
| right | 0.0000 to 1.0000, default 1.0000 |
| bottom | 0.0000 to 1.0000, default 1.0000 |
| ratio | Free / Original / 1:1 / 5:4 / 4:3 / 3:2 / 16:9 / 21:9 / 4:5 / 3:4 / 2:3 / 9:16; default free |

## ROTATE

Turns and flips the image. The canvas grows so that nothing is lost.

- Console name: `rotate`
- In: image
- Out: image, with the channels of its input
- Search words: geometry flip mirror straighten turn

| Parameter | Values |
| --- | --- |
| turn | 0 / 90 / 180 / 270; default 0 |
| angle | -45.00 to 45.00, default 0.00 |
| flip | None / Horizontal / Vertical; default none |
| sampling | Lanczos / Bicubic / Bilinear / Nearest / Area; default lanczos |

## RESAMPLE

Makes the image larger or smaller, down to a few pixels. Area averages what each new pixel covers, for clean blocks; Nearest keeps them sharp on the way up again.

- Console name: `resample`
- In: image
- Out: image, with the channels of its input
- Search words: geometry resize scale bin

| Parameter | Values |
| --- | --- |
| scale | 0.001 to 4.000, default 0.500 |
| sampling | Lanczos / Bicubic / Bilinear / Nearest / Area; default lanczos |
