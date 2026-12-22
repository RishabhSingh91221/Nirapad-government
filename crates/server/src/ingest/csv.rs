//! RFC 4180 CSV parser: quoted fields, doubled quotes, embedded commas and newlines, CRLF.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvError {
    UnterminatedQuote,
}

/// Parses the whole text into rows of fields. A trailing newline does not add an empty row.
pub fn parse(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => in_quotes = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                end_row(&mut rows, &mut row, &mut field);
            }
            '\n' => end_row(&mut rows, &mut row, &mut field),
            _ => field.push(ch),
        }
    }
    if in_quotes {
        return Err(CsvError::UnterminatedQuote);
    }
    if !field.is_empty() || !row.is_empty() {
        end_row(&mut rows, &mut row, &mut field);
    }
    Ok(rows)
}

fn end_row(rows: &mut Vec<Vec<String>>, row: &mut Vec<String>, field: &mut String) {
    row.push(std::mem::take(field));
    rows.push(std::mem::take(row));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_comma_stays_one_field() {
        let rows = parse("a,\"b,c\"\n").unwrap();
        assert_eq!(rows, vec![vec!["a".to_string(), "b,c".to_string()]]);
    }

    #[test]
    fn doubled_quote_unescapes_and_newline_stays_inside_field() {
        let rows = parse("\"say \"\"hi\"\"\nthere\"\n").unwrap();
        assert_eq!(rows, vec![vec!["say \"hi\"\nthere".to_string()]]);
    }

    #[test]
    fn crlf_and_missing_final_newline() {
        let rows = parse("x,y\r\n1,2").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1], vec!["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn unterminated_quote_is_refused() {
        assert_eq!(parse("\"open"), Err(CsvError::UnterminatedQuote));
    }
}
