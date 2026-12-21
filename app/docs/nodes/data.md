# DATA

[All nodes](README.md)

## FLOAT

A number that drives parameters of other nodes. It stays between min and max.

- Console name: `float`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: number value decimal slider

| Parameter | Values |
| --- | --- |
| value | any number, default 0.0000 |
| min | any number, default -100.0000 |
| max | any number, default 100.0000 |

## INT

A whole number. It drives sliders, and choices by their place in the list. It stays between min and max.

- Console name: `int`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: number integer count whole

| Parameter | Values |
| --- | --- |
| value | any number, default 0 |
| min | any number, default -1000 |
| max | any number, default 1000 |

## BOOL

On or off, for switches. A slider takes it as 1 or 0.

- Console name: `bool`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: switch toggle boolean on off

| Parameter | Values |
| --- | --- |
| value | Off / On; default off |

## COLOR

A color. Its red, green and blue can each drive a parameter.

- Console name: `color`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: rgb swatch picker tint

| Parameter | Values |
| --- | --- |
| red | 0.000 to 1.000, default 0.500 |
| green | 0.000 to 1.000, default 0.500 |
| blue | 0.000 to 1.000, default 0.500 |

## ENUM

An option by its name, for every choice that has one of that name.

- Console name: `enum`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: choice option menu mode list

| Parameter | Values |
| --- | --- |
| option | the name of an option |

## VECTOR

Three numbers. Each can drive a parameter of its own. All stay between min and max.

- Console name: `vector`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: number xyz triple position

| Parameter | Values |
| --- | --- |
| x | any number, default 0.0000 |
| y | any number, default 0.0000 |
| z | any number, default 0.0000 |
| min | any number, default -100.0000 |
| max | any number, default 100.0000 |

## CURVE

A curve that several nodes can share.

- Console name: `curve`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: spline points tone

| Parameter | Values |
| --- | --- |
| curve | a curve: points x,y from 0 to 1 |

## PATH

A file for Read File, or a folder for Write.

- Console name: `path`
- In: none
- Out: values that drive parameters of other nodes (drag the wire onto a node)
- Search words: file folder name location

| Parameter | Values |
| --- | --- |
| path | a file to read |
