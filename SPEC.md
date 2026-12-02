# Bianfu

## Goal

A binary crate, which is a command-line tool that reads CSV from 
stdin or from a file, and then plot a line chart specified by
the command-line arguments.

## Usage

```sh
# Read from a file
bianfu plot --file <filename> -x <x-label> -y <y1-label>:<y2-label>:...
    -yright <yright1-label>:...

# Read from stdin
bianfu plot -x <x-label> -y <y1-label>:<y2-label>:...
    -yright <yright1-label>:...
```

Therefore, `y` and `yright` values must be scalars, while `x` can be
catogorical values.

## Implementation

Use Rust's GPUI to make the plot.

## New Subcommand - aug

```
bianfu aug -f <filename> --pos <new-column-position> --expr <expr>
```

The file must be a csv.

What is expr? See below.

The expression evaluates to an array the same size of the all columns.
The expression is a string starting with a dollar sign and surrounding
the content carrying the semantic with "<>". For example:

```
--expr $<Cumsum(column_1)>
```

means the cumsum of column_1.

Rules:
- Function names should be a valid identifier, ideally a PascalCase one.
- No columns names shall contain `$` -> hard failure.
- Functions can be nested: Outer(Inner(lable, 1), 2) is valid.

Function arguments can be:

- Label name
- Constant
- Index expression that consists of a dollar sign and a non-negative 
  integer such as $0, $1, etc. The semantic of an index expression
  is determined by the function (the index expression itself does
  not have any meaning)

Function list;

- Cumsum(label) -> value[n] = array[0] + ... + array[n]
- Minus(label, $k) -> value[n] = array[n] - array[k]
- Minus(label, c) -> value[n] = array[n] - c
- Minus(label_a, label_b) -> value[n] = array_a[n] - array_b[n]
- Plus, Times, Div are similar to Minus
- Neg(label) -> value[n] = -array[n]



