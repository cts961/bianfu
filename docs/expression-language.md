# Expression language

Expressions are used by:

- `bianfu plot -x`, `-y`, and `--yright`
- `bianfu aug --expr`

An expression is always wrapped in `$<...>` and contains one function call.
Quote it in the shell:

```sh
bianfu plot -f data.csv -x date -y '$<Cumsum(revenue)>'
bianfu aug -f data.csv --pos 2 --expr '$<Minus(revenue, cost)>'
```

## Grammar

```text
expression := "$<" call ">"
call       := identifier "(" [argument {"," argument}] ")"
argument   := call | label | number | "$" digits
number     := a finite floating-point literal, e.g. 10, -2.5, 1e3
label      := a column name, matched after trimming whitespace
```

Function names must be valid identifiers. They are matched case-insensitively.

Whitespace around arguments, commas, parentheses, and the `$<`/`>` wrapper is
ignored:

```text
$< Plus( Cumsum(revenue) , 10 ) >
```

The expression must evaluate to one value per data row. A constant-only
expression such as `$<Plus(1, 2)>` is rejected because it is not a column.

## Arguments

### Column labels

A bare argument is first checked against the CSV headers.

```text
revenue
total revenue
revenue_2024
```

Labels may contain spaces. They must not contain `$`. For `plot`, labels used in
`-y`/`--yright` also cannot contain `:`, because `:` separates list entries.

Labels containing `,`, `(`, or `)` cannot be written in the expression grammar;
rename such columns before using them.

### Constants

A bare numeric argument is a constant. Constants may be negative, fractional, or
written in scientific notation.

```text
10
-2.5
1e3
```

A numeric-looking column name is interpreted as a constant rather than a label.

### Index expressions

An index expression is `$` followed by a non-negative integer:

```text
$0
$1
$17
```

The meaning of an index is defined by the function that receives it. Indices are
zero-based and are bounds-checked against the array operand.

## Functions

### `Cumsum(array)`

Returns the running total:

```text
result[n] = array[0] + array[1] + ... + array[n]
```

```sh
bianfu aug -f data.csv --pos 2 --expr '$<Cumsum(revenue)>'
```

Input:

```csv
date,revenue
2024-01-01,100
2024-01-02,120
2024-01-03,90
```

New column:

```csv
Cumsum(revenue)
100
220
310
```

### `Minus(a, b)` / `Plus(a, b)` / `Times(a, b)` / `Div(a, b)`

Two-argument arithmetic. Supported forms for the second operand:

| Form | Result |
| --- | --- |
| `Minus(array, $k)` | `array[n] - array[k]` |
| `Minus(array, constant)` | `array[n] - constant` |
| `Minus(array_a, array_b)` | `array_a[n] - array_b[n]` |

`Plus`, `Times`, and `Div` use the same forms:

```text
$<Plus(revenue, cost)>
$<Times(revenue, 2)>
$<Div(revenue, $0)>
```

The first operand may also be a nested call:

```text
$<Minus(Cumsum(revenue), $1)>
$<Times(Plus(revenue, cost), 2)>
```

Scalar-on-the-left forms such as `$<Div(100, revenue)>` are also supported. An
index expression needs an array operand; `$<Plus($0, 1)>` is an error.

`Div` reports an error when a divisor is zero. Any operation that produces a
non-finite value is also an error.

### `Neg(array)`

Negates every value:

```text
$<Neg(cost)>
```

## Nesting

Function calls may be nested to any depth:

```text
$<Plus(Cumsum(revenue), 10)>
$<Minus(Cumsum(revenue), $1)>
$<Plus(Times(cost, 2), revenue)>
```

The outer call must still produce a column. Nested calls may produce columns or
scalars, as long as the function receiving them accepts that shape.

## Evaluation and errors

- Referenced columns must contain finite numeric values.
- Missing or non-numeric referenced values are errors with the data-row number.
- Unknown functions, unknown labels, wrong argument counts, out-of-range indices,
  division by zero, and non-finite results are errors.
- For `plot`, rows with a blank x value are skipped. Rows with no usable y value
  are skipped unless an expression series is present, and expressions are
  evaluated over the remaining rows.
- For `aug`, expressions are evaluated over all data rows, and the result must
  contain one value per row.

## Examples

| Expression | Meaning |
| --- | --- |
| `$<Cumsum(revenue)>` | Cumulative revenue. |
| `$<Minus(revenue, cost)>` | Profit per row. |
| `$<Minus(revenue, $0)>` | Revenue relative to the first row. |
| `$<Plus(Cumsum(revenue), 10)>` | Cumulative revenue offset by 10. |
| `$<Div(revenue, cost)>` | Revenue-to-cost ratio. |
| `$<Neg(cost)>` | Negated cost. |
| `$<Times(Minus(revenue, cost), 2)>` | Twice the per-row profit. |
