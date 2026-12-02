use std::collections::{HashMap, HashSet};

use anyhow::{Result, anyhow, bail};

/// A parsed function call such as `Cumsum(revenue)` inside `$<...>`.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub name: String,
    pub args: Vec<Argument>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Argument {
    Call(Call),
    Label(String),
    Constant(f64),
    Index(usize),
}

/// A parsed expression plus the column names it references.
#[derive(Debug)]
pub struct ParsedExpr {
    pub call: Call,
    pub labels: Vec<String>,
}

/// Parse an expression. `columns` is used to tell labels apart from constants.
pub fn parse(input: &str, columns: &HashSet<String>) -> Result<ParsedExpr> {
    let mut parser = Parser {
        input,
        position: 0,
        columns,
    };

    parser.skip_whitespace();

    if parser.peek() != Some('$') {
        bail!("expression must start with '$<...>'");
    }
    parser.position += 1;
    parser.skip_whitespace();

    if parser.peek() != Some('<') {
        bail!("expression must use the form $<...>");
    }
    parser.position += 1;

    let call = parser.parse_call()?;
    parser.skip_whitespace();

    if parser.peek() != Some('>') {
        bail!("expected '>' at the end of the expression");
    }
    parser.position += 1;
    parser.skip_whitespace();

    if parser.position != input.len() {
        bail!(
            "unexpected trailing text in expression: {:?}",
            &input[parser.position..]
        );
    }

    let mut labels = Vec::new();
    call.collect_labels(&mut labels);

    Ok(ParsedExpr { call, labels })
}

/// Evaluate a parsed expression against numeric columns. The result is one
/// value per CSV data row.
pub fn evaluate(call: &Call, columns: &HashMap<String, Vec<f64>>) -> Result<Vec<f64>> {
    match evaluate_call(call, columns)? {
        Value::Array(values) => Ok(values),
        Value::Scalar(_) => bail!("expression must produce a column, not a single value"),
        Value::Index(index) => bail!("index expression ${index} cannot be the whole result"),
    }
}

struct Parser<'a> {
    input: &'a str,
    position: usize,
    columns: &'a HashSet<String>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.input[self.position..].chars().next()
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.position += self.peek().unwrap().len_utf8();
        }
    }

    fn parse_call(&mut self) -> Result<Call> {
        self.skip_whitespace();

        if self.peek() == Some('$') {
            bail!(
                "function names do not start with '$'; write functions as Name(...) inside $<...>"
            );
        }

        let name = self.parse_identifier()?;
        self.skip_whitespace();

        if self.peek() != Some('(') {
            bail!("expected '(' after function name {name}");
        }
        self.position += 1;
        self.skip_whitespace();

        let mut args = Vec::new();

        if self.peek() == Some(')') {
            self.position += 1;
        } else {
            loop {
                args.push(self.parse_argument()?);
                self.skip_whitespace();

                match self.peek() {
                    Some(',') => {
                        self.position += 1;
                        self.skip_whitespace();
                        if self.peek() == Some(')') {
                            bail!("trailing comma in {name}(...)");
                        }
                    }
                    Some(')') => {
                        self.position += 1;
                        break;
                    }
                    Some(found) => bail!("expected ',' or ')' in {name}(...), found {found:?}"),
                    None => bail!("unterminated call to {name}(...)"),
                }
            }
        }

        validate_arity(&name, &args)?;

        Ok(Call { name, args })
    }

    fn parse_identifier(&mut self) -> Result<String> {
        let start = self.position;

        while let Some(found) = self.peek() {
            if found.is_ascii_alphanumeric() || found == '_' {
                self.position += found.len_utf8();
            } else {
                break;
            }
        }

        let name = &self.input[start..self.position];
        if name.is_empty() {
            bail!("expected a function name after '$'");
        }
        if name.starts_with(|character: char| character.is_ascii_digit()) {
            bail!("invalid function name {name:?}");
        }

        Ok(name.to_string())
    }

    fn parse_argument(&mut self) -> Result<Argument> {
        self.skip_whitespace();

        match self.peek() {
            Some('$') => {
                self.position += 1;

                if self
                    .peek()
                    .is_some_and(|character| character.is_ascii_digit())
                {
                    let digits_start = self.position;
                    while self
                        .peek()
                        .is_some_and(|character| character.is_ascii_digit())
                    {
                        self.position += 1;
                    }
                    let digits = &self.input[digits_start..self.position];
                    let index = digits
                        .parse::<usize>()
                        .map_err(|_| anyhow!("invalid index ${digits}"))?;
                    return Ok(Argument::Index(index));
                }

                bail!(
                    "function names do not start with '$'; write functions as Name(...) inside $<...>"
                )
            }
            Some(_) => {
                let start = self.position;

                // A bare identifier followed by `(` is a nested function call;
                // otherwise the whole run is a label or constant.
                if self
                    .peek()
                    .is_some_and(|character| character.is_ascii_alphabetic() || character == '_')
                {
                    self.parse_identifier()?;
                    self.skip_whitespace();
                    if self.peek() == Some('(') {
                        self.position = start;
                        return Ok(Argument::Call(self.parse_call()?));
                    }
                    self.position = start;
                }

                while let Some(found) = self.peek() {
                    if found == ',' || found == ')' {
                        break;
                    }
                    self.position += found.len_utf8();
                }

                let token = self.input[start..self.position].trim();
                if token.is_empty() {
                    bail!("expected a label, constant, or index expression");
                }

                if let Ok(value) = token.parse::<f64>() {
                    if !value.is_finite() {
                        bail!("constant {token:?} is not finite");
                    }
                    return Ok(Argument::Constant(value));
                }

                if self.columns.contains(token) {
                    return Ok(Argument::Label(token.to_string()));
                }

                bail!(
                    "unknown column or constant {token:?}; expected a column name, a number, or an index like $0"
                );
            }
            None => bail!("expected an argument"),
        }
    }
}

fn validate_arity(name: &str, args: &[Argument]) -> Result<()> {
    let arity = match name.to_ascii_lowercase().as_str() {
        "cumsum" | "neg" => 1,
        "minus" | "plus" | "times" | "div" => 2,
        _ => bail!(
            "unknown function {name}; supported functions are Cumsum, Minus, Plus, Times, Div, and Neg"
        ),
    };

    if args.len() != arity {
        bail!("{name} expects {arity} argument(s), but got {}", args.len());
    }

    Ok(())
}

impl Call {
    fn collect_labels(&self, labels: &mut Vec<String>) {
        for argument in &self.args {
            match argument {
                Argument::Label(label) => {
                    if !labels.iter().any(|existing| existing == label) {
                        labels.push(label.clone());
                    }
                }
                Argument::Call(call) => call.collect_labels(labels),
                Argument::Constant(_) | Argument::Index(_) => {}
            }
        }
    }
}

enum Value {
    Array(Vec<f64>),
    Scalar(f64),
    Index(usize),
}

fn evaluate_call(call: &Call, columns: &HashMap<String, Vec<f64>>) -> Result<Value> {
    let name = call.name.to_ascii_lowercase();

    match name.as_str() {
        "cumsum" => {
            let values = expect_array(evaluate_argument(&call.args[0], columns)?, "Cumsum")?;
            let mut total = 0.0;
            let mut result = Vec::with_capacity(values.len());

            for (index, value) in values.iter().enumerate() {
                total += value;
                if !total.is_finite() {
                    bail!(
                        "Cumsum produced a non-finite value at data row {}",
                        index + 1
                    );
                }
                result.push(total);
            }

            Ok(Value::Array(result))
        }
        "neg" => {
            let values = expect_array(evaluate_argument(&call.args[0], columns)?, "Neg")?;
            Ok(Value::Array(
                values.into_iter().map(|value| -value).collect(),
            ))
        }
        "minus" | "plus" | "times" | "div" => {
            let left = evaluate_argument(&call.args[0], columns)?;
            let right = evaluate_argument(&call.args[1], columns)?;
            apply_binary(&name, left, right)
        }
        _ => unreachable!("function names are validated during parsing"),
    }
}

fn evaluate_argument(argument: &Argument, columns: &HashMap<String, Vec<f64>>) -> Result<Value> {
    match argument {
        Argument::Call(call) => evaluate_call(call, columns),
        Argument::Label(label) => columns
            .get(label)
            .cloned()
            .map(Value::Array)
            .ok_or_else(|| anyhow!("column {label:?} was not found")),
        Argument::Constant(value) => Ok(Value::Scalar(*value)),
        Argument::Index(index) => Ok(Value::Index(*index)),
    }
}

fn expect_array(value: Value, function: &str) -> Result<Vec<f64>> {
    match value {
        Value::Array(values) => Ok(values),
        Value::Scalar(_) => bail!("{function} expects a column argument, not a constant"),
        Value::Index(index) => bail!("{function} cannot use index ${index} without a column"),
    }
}

fn apply_binary(operator: &str, left: Value, right: Value) -> Result<Value> {
    match (left, right) {
        (Value::Array(left), Value::Array(right)) => {
            if left.len() != right.len() {
                bail!(
                    "cannot combine columns with different lengths ({} and {})",
                    left.len(),
                    right.len()
                );
            }

            let mut result = Vec::with_capacity(left.len());
            for (index, (left, right)) in left.iter().zip(right.iter()).enumerate() {
                result.push(apply_operator(operator, *left, *right, index)?);
            }
            Ok(Value::Array(result))
        }
        (Value::Array(values), Value::Scalar(scalar)) => {
            apply_scalar_right(operator, &values, scalar)
        }
        (Value::Scalar(scalar), Value::Array(values)) => {
            apply_scalar_left(operator, scalar, &values)
        }
        (Value::Array(values), Value::Index(index)) => {
            let scalar = array_index(&values, index)?;
            apply_scalar_right(operator, &values, scalar)
        }
        (Value::Index(index), Value::Array(values)) => {
            let scalar = array_index(&values, index)?;
            apply_scalar_left(operator, scalar, &values)
        }
        (Value::Scalar(left), Value::Scalar(right)) => {
            Ok(Value::Scalar(apply_operator(operator, left, right, 0)?))
        }
        (Value::Index(index), Value::Scalar(_)) | (Value::Scalar(_), Value::Index(index)) => {
            bail!("index expression ${index} needs a column operand")
        }
        (Value::Index(first), Value::Index(second)) => {
            bail!("index expressions ${first} and ${second} need a column operand")
        }
    }
}

fn apply_scalar_right(operator: &str, values: &[f64], scalar: f64) -> Result<Value> {
    let mut result = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        result.push(apply_operator(operator, *value, scalar, index)?);
    }
    Ok(Value::Array(result))
}

fn apply_scalar_left(operator: &str, scalar: f64, values: &[f64]) -> Result<Value> {
    let mut result = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        result.push(apply_operator(operator, scalar, *value, index)?);
    }
    Ok(Value::Array(result))
}

fn array_index(values: &[f64], index: usize) -> Result<f64> {
    values.get(index).copied().ok_or_else(|| {
        anyhow!(
            "index ${index} is out of range for a column with {} rows",
            values.len()
        )
    })
}

fn apply_operator(operator: &str, left: f64, right: f64, row: usize) -> Result<f64> {
    let value = match operator {
        "minus" => left - right,
        "plus" => left + right,
        "times" => left * right,
        "div" => {
            if right == 0.0 {
                bail!("division by zero at data row {}", row + 1);
            }
            left / right
        }
        _ => unreachable!("operator names are validated during parsing"),
    };

    if !value.is_finite() {
        bail!(
            "{operator} produced a non-finite value at data row {}",
            row + 1
        );
    }

    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn columns() -> HashMap<String, Vec<f64>> {
        HashMap::from([
            ("a".to_string(), vec![1.0, 2.0, 3.0]),
            ("b".to_string(), vec![10.0, 20.0, 30.0]),
        ])
    }

    fn evaluate_expression(expression: &str) -> Result<Vec<f64>> {
        let columns = columns();
        let names = columns.keys().cloned().collect();
        let parsed = parse(expression, &names)?;
        evaluate(&parsed.call, &columns)
    }

    #[test]
    fn cumsum_is_running_total() {
        assert_eq!(
            evaluate_expression("$<Cumsum(a)>").unwrap(),
            vec![1.0, 3.0, 6.0]
        );
    }

    #[test]
    fn minus_supports_constants_columns_and_indices() {
        assert_eq!(
            evaluate_expression("$<Minus(a, 1)>").unwrap(),
            vec![0.0, 1.0, 2.0]
        );
        assert_eq!(
            evaluate_expression("$<Minus(a, $0)>").unwrap(),
            vec![0.0, 1.0, 2.0]
        );
        assert_eq!(
            evaluate_expression("$<Minus(a, b)>").unwrap(),
            vec![-9.0, -18.0, -27.0]
        );
    }

    #[test]
    fn plus_times_and_div_work() {
        assert_eq!(
            evaluate_expression("$<Plus(a, 2)>").unwrap(),
            vec![3.0, 4.0, 5.0]
        );
        assert_eq!(
            evaluate_expression("$<Times(a, 3)>").unwrap(),
            vec![3.0, 6.0, 9.0]
        );
        assert_eq!(
            evaluate_expression("$<Div(b, 10)>").unwrap(),
            vec![1.0, 2.0, 3.0]
        );
    }

    #[test]
    fn neg_negates_each_value() {
        assert_eq!(
            evaluate_expression("$<Neg(a)>").unwrap(),
            vec![-1.0, -2.0, -3.0]
        );
    }

    #[test]
    fn functions_can_be_nested() {
        assert_eq!(
            evaluate_expression("$<Plus(Cumsum(a), 10)>").unwrap(),
            vec![11.0, 13.0, 16.0]
        );
        assert_eq!(
            evaluate_expression("$<Minus(Cumsum(a), $1)>").unwrap(),
            vec![-2.0, 0.0, 3.0]
        );
    }

    #[test]
    fn function_names_do_not_take_a_dollar_prefix() {
        let names = columns().keys().cloned().collect();
        let error = parse("$<Plus($Cumsum(a), 10)>", &names).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("function names do not start with '$'")
        );
    }

    #[test]
    fn expression_requires_the_dollar_angle_wrapper() {
        let names = columns().keys().cloned().collect();
        let error = parse("Cumsum(a)", &names).unwrap_err();
        assert!(error.to_string().contains("must start with '$<...>'"));

        let error = parse("$Cumsum(a)", &names).unwrap_err();
        assert!(error.to_string().contains("must use the form $<...>"));
    }

    #[test]
    fn whitespace_and_case_do_not_matter() {
        assert_eq!(
            evaluate_expression(" $< cumsUM( a ) > ").unwrap(),
            vec![1.0, 3.0, 6.0]
        );
        assert_eq!(
            evaluate_expression("$<Minus( a , $0 )>").unwrap(),
            vec![0.0, 1.0, 2.0]
        );
    }

    #[test]
    fn index_out_of_range_is_an_error() {
        let error = evaluate_expression("$<Minus(a, $9)>").unwrap_err();
        assert!(error.to_string().contains("index $9 is out of range"));
    }

    #[test]
    fn division_by_zero_is_an_error() {
        let error = evaluate_expression("$<Div(a, 0)>").unwrap_err();
        assert!(error.to_string().contains("division by zero"));
    }

    #[test]
    fn unknown_function_is_an_error() {
        let names = columns().keys().cloned().collect();
        let error = parse("$<Outer(a, 1)>", &names).unwrap_err();
        assert!(error.to_string().contains("unknown function Outer"));
    }

    #[test]
    fn top_level_scalar_is_not_a_column() {
        let error = evaluate_expression("$<Plus(1, 2)>").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("expression must produce a column")
        );
    }

    #[test]
    fn unknown_labels_are_rejected() {
        let names = columns().keys().cloned().collect();
        let error = parse("$<Cumsum(missing)>", &names).unwrap_err();
        assert!(error.to_string().contains("unknown column or constant"));
    }

    #[test]
    fn trailing_text_is_rejected() {
        let names = columns().keys().cloned().collect();
        let error = parse("$<Cumsum(a)> extra", &names).unwrap_err();
        assert!(error.to_string().contains("unexpected trailing text"));
    }
}
