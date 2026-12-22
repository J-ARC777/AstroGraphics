# BUFFER / IO

[All nodes](README.md)

## READ FILE

Loads a TIFF, FITS, PNG or JPG image. Debayer turns a raw one-channel color sensor image into colors as it loads (bilinear), with the pattern of the camera.

- Console name: `read_file`
- In: none
- Out: image, with the channels of its input
- Search words: open load import file debayer bayer cfa raw demosaic

| Parameter | Values |
| --- | --- |
| file | a file to read |
| data | Auto / Linear / Normalized; default auto |
| debayer | Off / RGGB / BGGR / GRBG / GBRG; default off |

## READ SEQUENCE

Loads the images of a folder one at a time. The graph after it works on each: step through them, and EXPORT ALL on a Write node writes one file for every image. Opening one image picks its whole folder.

- Console name: `read_sequence`
- In: none
- Out: image, with the channels of its input
- Search words: open load import files folder frames batch series lights subs

| Parameter | Values |
| --- | --- |
| file | a file to read |
| data | Auto / Linear / Normalized; default auto |
| only | a part of the file names; empty for all images |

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

## DOT

A point that a wire goes through. Drag it to lead the wire around other nodes.

- Console name: `dot`
- In: none
- Out: image, with the channels of its input
- Search words: wire route reroute elbow point

| Parameter | Values |
| --- | --- |
| type | Image / Mask / Stars; default image |

## FRAME

A titled frame around nodes. Drag its title to move what is inside, and its corner to change the size.

- Console name: `frame`
- In: none
- Out: none
- Search words: backdrop group box comment note color title

| Parameter | Values |
| --- | --- |
| width | 180 to 20000, default 720 |
| height | 108 to 20000, default 360 |
| color | Grey / Blue / Green / Amber / Red / Purple; default grey |
