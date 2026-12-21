# BUFFER / IO

[All nodes](README.md)

## READ FILE

Loads a TIFF, FITS, PNG or JPG image.

- Console name: `read_file`
- In: none
- Out: image, with the channels of its input
- Search words: open load import file

| Parameter | Values |
| --- | --- |
| file | a file to read |
| data | Auto / Linear / Normalized; default auto |

## INPUT

Inside a subgraph: brings in an image, mask or stars from outside.

- Console name: `input`
- In: none
- Out: image, with the channels of its input
- Search words: subgraph in

| Parameter | Values |
| --- | --- |
| type | Image / Mask / Stars; default image |

## OUTPUT

Inside a subgraph: what is wired to it comes out of the subgraph.

- Console name: `output`
- In: none
- Out: image, with the channels of its input
- Search words: subgraph out result null

| Parameter | Values |
| --- | --- |
| type | Image / Mask / Stars; default image |

## WRITE

Saves its input as TIFF, FITS, PNG or JPG in a folder when you press EXPORT. It never writes over a file.

- Console name: `write`
- In: image
- Out: none
- Search words: save export output file

| Parameter | Values |
| --- | --- |
| folder | a folder |
| name | a file name |
| depth | As source / 32F / 16 / 8; default as source |

## SWITCH

Passes on one of its four inputs. Wire versions in and choose, or let an Int or Enum node choose.

- Console name: `switch`
- In: image, image, image, image
- Out: the image of the chosen input
- Search words: select choose alternative version utility

| Parameter | Values |
| --- | --- |
| input | 1 / 2 / 3 / 4; default 1 |
