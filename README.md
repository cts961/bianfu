# bianfu (蝙蝠)

[![macOS (Apple Silicon)](https://github.com/cts961/bianfu/actions/workflows/macos.yml/badge.svg)](https://github.com/cts961/bianfu/actions/workflows/macos.yml)

Bianfu ("bat") is a command-line toolkit for CSV data. It currently provides:

- **`plot`** — draw a line chart in a native [GPUI](https://gpui.rs) window.
- **`aug`** — evaluate an expression and add the result as a new CSV column.

![bianfu plot screenshot](docs/screenshot.png)

## Features

- Read CSV from a file or standard input.
- Numeric or categorical x-axes, including dates.
- Multiple series on independent left and right y-axes.
- Expressions such as `$<Cumsum(revenue)>` accepted directly by `plot` and `aug`.
- Dark chart theme with a legend, grid, nice tick ranges, and right-axis dashed lines.
- In-place CSV augmentation with an atomic temporary-file replacement.
- Clear errors for invalid expressions, missing columns, bad indices, and division by zero.

## Requirements

- A recent Rust toolchain with edition 2024 support.
- A desktop session and a GPU/driver that supports Vulkan (or the platform
  equivalent for GPUI).

On Linux, the runtime needs `libxkbcommon` and `libxcb`. `build.rs` creates
linker aliases for systems that only ship the versioned `.so` files without the
usual `-dev` symlinks. On macOS, install Xcode and its command-line tools; GPUI
uses Metal.

The project is tested on Linux and on Apple Silicon macOS (arm64) in CI.

## Install

From a checkout:

```sh
cargo install --path .
```

Or directly from GitHub:

```sh
cargo install --git https://github.com/cts961/bianfu
```

The installed binary is `bianfu`.

To build without installing:

```sh
cargo build --release
# target/release/bianfu
```

## Quick start

The repository includes [`samples/monthly.csv`](samples/monthly.csv):

```csv
month,revenue,cost,headcount
Jan,120,80,12
...
```

Plot revenue and cost on the left axis and headcount on the right:

```sh
bianfu plot -f samples/monthly.csv -x month -y revenue:cost --yright headcount
```

Plot a computed cumulative series next to the original column:

```sh
bianfu plot -f samples/monthly.csv -x month -y '$<Cumsum(revenue)>:revenue'
```

Add a computed `profit` column in place:

```sh
cp samples/monthly.csv /tmp/monthly.csv
bianfu aug -f /tmp/monthly.csv --pos 2 --expr '$<Minus(revenue, cost)>' --name profit -I
```

## `bianfu plot`

```sh
# Read from a file
bianfu plot --file data.csv -x date -y revenue:cost

# Read from stdin, with a second series on the right-hand axis
cat data.csv | bianfu plot -x date -y revenue --yright temperature
```

`-x` selects the x-axis column or expression. A numeric column or expression
produces a numeric axis; anything else is treated as a categorical axis.

`-y` and `--yright` accept column names or `$<...>` expressions. Separate
multiple entries with `:`. The single-dash spelling `-yright` is also accepted.

```sh
# Expressions and plain columns can be mixed
bianfu plot -f data.csv -x date -y '$<Cumsum(revenue)>:revenue'

# Use an expression for the x-axis too
bianfu plot -f data.csv -x '$<Cumsum(t)>' -y value
```

Plain numeric columns may contain missing or invalid cells; those become gaps in
the line. Columns referenced by an expression must be numeric. Rows with a blank
x value, or with no usable y value, are skipped.

### `plot` options

| Option | Description |
| --- | --- |
| `-f`, `--file <FILE>` | CSV file to read. Defaults to stdin. |
| `-x`, `--x <COLUMN\|EXPR>` | Column or `$<...>` expression for the x-axis. |
| `-y <COLUMN\|EXPR[:...]>` | Left-axis columns or expressions. |
| `-yright <COLUMN\|EXPR[:...]>` | Right-axis columns or expressions. |
| `--title <TEXT>` | Override the window title. |
| `--width <PIXELS>` | Initial window width (default 1180). |
| `--height <PIXELS>` | Initial window height (default 720). |

Solid lines use the left axis; dashed lines use the right axis. Close the window
to exit.

## `bianfu aug`

`aug` reads a CSV file, evaluates an expression, and inserts the resulting column
at a chosen position.

```sh
# Write the augmented CSV to stdout
bianfu aug -f data.csv --pos 2 --expr '$<Cumsum(revenue)>'

# Replace the input file in place (no stdout)
bianfu aug -f data.csv --pos 2 --expr '$<Cumsum(revenue)>' -I
```

`--pos` is zero-based: `0` inserts before the first column, and a value equal to
the column count appends after the last column.

The new column is named after the expression with `$` removed, for example
`Cumsum(revenue)`. Use `--name` to choose a different name. Input column names
must not contain `$`.

With `-I`, `aug` writes to a temporary file in the same directory and replaces
the input only after the expression succeeds. A failed run leaves the original
file untouched. Without `-I`, the augmented CSV is written to stdout.

### `aug` options

| Option | Description |
| --- | --- |
| `-f`, `--file <FILE>` | CSV file to read. |
| `--pos <INDEX>` | Zero-based insertion position. |
| `--expr <EXPR>` | Expression wrapped in `$<...>`. |
| `--name <NAME>` | New column name. Defaults to the expression without `$`. |
| `-I`, `--in-place` | Replace the input file in place; no stdout. |

Only columns referenced by the expression need to be numeric; all other columns
are copied through unchanged.

## Expressions

Expressions are shared by `plot` and `aug`. They are wrapped in `$<...>` and
contain a function call. Quote the expression in the shell because `<` and `>`
are shell redirections.

```text
$<Cumsum(revenue)>
$<Minus(revenue, cost)>
$<Minus(revenue, $0)>
$<Plus(Cumsum(revenue), 10)>
```

| Function | Result |
| --- | --- |
| `Cumsum(array)` | Running total. |
| `Minus(array, $k)` | `array[n] - array[k]` for every row. |
| `Minus(array, constant)` | `array[n] - constant`. |
| `Minus(array_a, array_b)` | Element-wise subtraction. |
| `Plus`, `Times`, `Div` | Same argument forms as `Minus`. |
| `Neg(array)` | Negation. |

Function names are case-insensitive, functions can be nested, and arguments may
be column names, numeric constants, index expressions such as `$0`/`$1`, or
nested calls.

See [docs/expression-language.md](docs/expression-language.md) for the full
grammar, index semantics, and examples.

## CSV rules

- The first row must be a header row.
- Column names are matched after trimming surrounding whitespace.
- Column names must not contain `$`.
- Columns used in expressions must contain finite numeric values.
- For `plot`, missing ordinary y-values become gaps; blank x-values and rows
  with no usable y-values are skipped.
- For `plot`, labels and expressions are separated with `:`; avoid `:` inside
  column labels used with `plot`.

## Development

```sh
cargo fmt
cargo test
cargo build
```

Project layout:

- `src/main.rs` — command dispatch and plot orchestration.
- `src/cli.rs` — clap definitions and argument tests.
- `src/data.rs` — CSV loading, row filtering, and plot expressions.
- `src/chart.rs` — GPUI chart view and rendering.
- `src/expr.rs` — expression parser and evaluator.
- `src/aug.rs` — CSV augmentation and in-place replacement.
- `build.rs` — Linux linker aliases for versioned runtime libraries.

## License

MIT. See [LICENSE](LICENSE).
