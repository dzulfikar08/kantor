//! What the Insert Function dialog knows about functions: a category, the
//! arguments and a line of description for the ones people use most. Every
//! other function the engine has is listed by name, under Other.

use std::sync::OnceLock;

use kantor_ui::i18n::{t, tk};
use sheets_engine::formula;

/// Excel's function categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category {
    Math,
    Stats,
    Logical,
    Text,
    Date,
    Lookup,
    Financial,
    Info,
    Other,
}

impl Category {
    pub(crate) const ALL: [Category; 9] = [
        Self::Math,
        Self::Stats,
        Self::Logical,
        Self::Text,
        Self::Date,
        Self::Lookup,
        Self::Financial,
        Self::Info,
        Self::Other,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Math => t("Math & Trig"),
            Self::Stats => t("Statistical"),
            Self::Logical => t("Logical"),
            Self::Text => t("Text"),
            Self::Date => t("Date & Time"),
            Self::Lookup => t("Lookup & Reference"),
            Self::Financial => t("Financial"),
            Self::Info => t("Information"),
            Self::Other => t("Other"),
        }
    }
}

/// A function of the dialog's list.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FunctionHelp {
    pub category: Category,
    pub name: &'static str,
    /// Its arguments as Excel writes them, optional ones in brackets
    /// (`None`: not described).
    pub args: Option<&'static str>,
    /// An English line (a catalog key), or "".
    pub about: &'static str,
}

impl FunctionHelp {
    /// `SUM(number1, [number2], …)`.
    pub(crate) fn syntax(&self) -> String {
        format!("{}({})", self.name, self.args.unwrap_or("…"))
    }
}

/// Every function of the engine, by name.
pub(crate) fn functions() -> &'static [FunctionHelp] {
    static ALL: OnceLock<Vec<FunctionHelp>> = OnceLock::new();
    ALL.get_or_init(|| {
        formula::function_names()
            .iter()
            .map(|name| {
                let known = DESCRIBED.iter().find(|d| d.1 == name.as_str());
                known.map_or(
                    FunctionHelp {
                        category: Category::Other,
                        name,
                        args: None,
                        about: "",
                    },
                    |&(category, name, args, about)| FunctionHelp {
                        category,
                        name,
                        args: Some(args),
                        about,
                    },
                )
            })
            .collect()
    })
}

/// The functions (indices into `all`) of `category` (`None`: all) that match
/// what was typed: by name first, then by the English line or `translated`
/// one.
pub(crate) fn matching(
    all: &[FunctionHelp],
    category: Option<Category>,
    typed: &str,
    translated: impl Fn(&'static str) -> &'static str,
) -> Vec<usize> {
    let typed = typed.trim().trim_start_matches('=').to_lowercase();
    let rank = |f: &FunctionHelp| {
        let name = f.name.to_lowercase();
        if name.starts_with(&typed) {
            Some(0)
        } else if name.contains(&typed) {
            Some(1)
        } else if [f.about, translated(f.about)]
            .iter()
            .any(|a| a.to_lowercase().contains(&typed))
        {
            Some(2)
        } else {
            None
        }
    };
    let mut hits: Vec<(u8, usize)> = all
        .iter()
        .enumerate()
        .filter(|(_, f)| category.is_none_or(|c| c == f.category))
        .filter_map(|(i, f)| Some((rank(f)?, i)))
        .collect();
    hits.sort_unstable();
    hits.into_iter().map(|(_, i)| i).collect()
}

/// Category, name, arguments and what it does.
type Described = (Category, &'static str, &'static str, &'static str);

const DESCRIBED: &[Described] = &[
    (
        Category::Math,
        "SUM",
        "number1, [number2], …",
        tk("Adds numbers, cells and ranges"),
    ),
    (
        Category::Math,
        "SUMIF",
        "range, criteria, [sum_range]",
        tk("Adds the cells that meet a condition"),
    ),
    (
        Category::Math,
        "SUMIFS",
        "sum_range, criteria_range1, criteria1, …",
        tk("Adds the cells that meet several conditions"),
    ),
    (
        Category::Math,
        "SUMPRODUCT",
        "array1, [array2], …",
        tk("Multiplies matching cells of ranges and adds the products"),
    ),
    (
        Category::Math,
        "SUBTOTAL",
        "function_num, ref1, [ref2], …",
        tk("Totals a list, leaving out rows a filter hides"),
    ),
    (
        Category::Math,
        "PRODUCT",
        "number1, [number2], …",
        tk("Multiplies numbers"),
    ),
    (
        Category::Math,
        "ROUND",
        "number, num_digits",
        tk("Rounds a number to a number of digits"),
    ),
    (
        Category::Math,
        "ROUNDUP",
        "number, num_digits",
        tk("Rounds a number up, away from zero"),
    ),
    (
        Category::Math,
        "ROUNDDOWN",
        "number, num_digits",
        tk("Rounds a number down, towards zero"),
    ),
    (
        Category::Math,
        "MROUND",
        "number, multiple",
        tk("Rounds a number to the nearest multiple"),
    ),
    (
        Category::Math,
        "CEILING",
        "number, significance",
        tk("Rounds a number up to a multiple"),
    ),
    (
        Category::Math,
        "FLOOR",
        "number, significance",
        tk("Rounds a number down to a multiple"),
    ),
    (
        Category::Math,
        "INT",
        "number",
        tk("Rounds a number down to a whole number"),
    ),
    (
        Category::Math,
        "TRUNC",
        "number, [num_digits]",
        tk("Cuts a number off without rounding it"),
    ),
    (
        Category::Math,
        "ABS",
        "number",
        tk("Gives a number without its sign"),
    ),
    (
        Category::Math,
        "MOD",
        "number, divisor",
        tk("Gives the remainder of a division"),
    ),
    (
        Category::Math,
        "POWER",
        "number, power",
        tk("Raises a number to a power"),
    ),
    (
        Category::Math,
        "SQRT",
        "number",
        tk("Gives the square root of a number"),
    ),
    (Category::Math, "EXP", "number", tk("Raises e to a power")),
    (
        Category::Math,
        "LN",
        "number",
        tk("Gives the natural logarithm of a number"),
    ),
    (
        Category::Math,
        "LOG",
        "number, [base]",
        tk("Gives the logarithm of a number to a base"),
    ),
    (
        Category::Math,
        "LOG10",
        "number",
        tk("Gives the base-10 logarithm of a number"),
    ),
    (Category::Math, "PI", "", tk("Gives the number pi")),
    (
        Category::Math,
        "SIN",
        "number",
        tk("Gives the sine of an angle in radians"),
    ),
    (
        Category::Math,
        "COS",
        "number",
        tk("Gives the cosine of an angle in radians"),
    ),
    (
        Category::Math,
        "TAN",
        "number",
        tk("Gives the tangent of an angle in radians"),
    ),
    (
        Category::Math,
        "RAND",
        "",
        tk("Gives a random number from 0 to 1"),
    ),
    (
        Category::Math,
        "RANDBETWEEN",
        "bottom, top",
        tk("Gives a random whole number between two numbers"),
    ),
    (
        Category::Math,
        "SEQUENCE",
        "rows, [columns], [start], [step]",
        tk("Gives a list of numbers in sequence"),
    ),
    (
        Category::Stats,
        "AVERAGE",
        "number1, [number2], …",
        tk("Gives the average of numbers"),
    ),
    (
        Category::Stats,
        "AVERAGEIF",
        "range, criteria, [average_range]",
        tk("Averages the cells that meet a condition"),
    ),
    (
        Category::Stats,
        "AVERAGEIFS",
        "average_range, criteria_range1, criteria1, …",
        tk("Averages the cells that meet several conditions"),
    ),
    (
        Category::Stats,
        "COUNT",
        "value1, [value2], …",
        tk("Counts the cells that hold numbers"),
    ),
    (
        Category::Stats,
        "COUNTA",
        "value1, [value2], …",
        tk("Counts the cells that aren't empty"),
    ),
    (
        Category::Stats,
        "COUNTBLANK",
        "range",
        tk("Counts the empty cells of a range"),
    ),
    (
        Category::Stats,
        "COUNTIF",
        "range, criteria",
        tk("Counts the cells that meet a condition"),
    ),
    (
        Category::Stats,
        "COUNTIFS",
        "criteria_range1, criteria1, …",
        tk("Counts the rows that meet several conditions"),
    ),
    (
        Category::Stats,
        "MAX",
        "number1, [number2], …",
        tk("Gives the largest number"),
    ),
    (
        Category::Stats,
        "MIN",
        "number1, [number2], …",
        tk("Gives the smallest number"),
    ),
    (
        Category::Stats,
        "MAXIFS",
        "max_range, criteria_range1, criteria1, …",
        tk("Gives the largest number that meets conditions"),
    ),
    (
        Category::Stats,
        "MINIFS",
        "min_range, criteria_range1, criteria1, …",
        tk("Gives the smallest number that meets conditions"),
    ),
    (
        Category::Stats,
        "MEDIAN",
        "number1, [number2], …",
        tk("Gives the middle number"),
    ),
    (
        Category::Stats,
        "MODE.SNGL",
        "number1, [number2], …",
        tk("Gives the number that occurs most often"),
    ),
    (
        Category::Stats,
        "LARGE",
        "array, k",
        tk("Gives the k-th largest number"),
    ),
    (
        Category::Stats,
        "SMALL",
        "array, k",
        tk("Gives the k-th smallest number"),
    ),
    (
        Category::Stats,
        "RANK.EQ",
        "number, ref, [order]",
        tk("Gives the rank of a number in a list"),
    ),
    (
        Category::Stats,
        "STDEV.S",
        "number1, [number2], …",
        tk("Gives the standard deviation of a sample"),
    ),
    (
        Category::Stats,
        "STDEV.P",
        "number1, [number2], …",
        tk("Gives the standard deviation of a whole population"),
    ),
    (
        Category::Stats,
        "VAR.S",
        "number1, [number2], …",
        tk("Gives the variance of a sample"),
    ),
    (
        Category::Stats,
        "PERCENTILE.INC",
        "array, k",
        tk("Gives the k-th percentile of a range"),
    ),
    (
        Category::Stats,
        "QUARTILE.INC",
        "array, quart",
        tk("Gives a quartile of a range"),
    ),
    (
        Category::Stats,
        "CORREL",
        "array1, array2",
        tk("Gives the correlation of two ranges"),
    ),
    (
        Category::Logical,
        "IF",
        "logical_test, value_if_true, [value_if_false]",
        tk("Gives one value when a condition is true and another when it isn't"),
    ),
    (
        Category::Logical,
        "IFS",
        "logical_test1, value_if_true1, …",
        tk("Gives the value of the first condition that is true"),
    ),
    (
        Category::Logical,
        "AND",
        "logical1, [logical2], …",
        tk("Gives TRUE when every condition is true"),
    ),
    (
        Category::Logical,
        "OR",
        "logical1, [logical2], …",
        tk("Gives TRUE when any condition is true"),
    ),
    (
        Category::Logical,
        "NOT",
        "logical",
        tk("Turns TRUE into FALSE and FALSE into TRUE"),
    ),
    (
        Category::Logical,
        "IFERROR",
        "value, value_if_error",
        tk("Gives another value when a formula has an error"),
    ),
    (
        Category::Logical,
        "IFNA",
        "value, value_if_na",
        tk("Gives another value when a formula gives #N/A"),
    ),
    (
        Category::Logical,
        "SWITCH",
        "expression, value1, result1, [default], …",
        tk("Gives the result that goes with a matching value"),
    ),
    (
        Category::Text,
        "CONCAT",
        "text1, [text2], …",
        tk("Joins texts and ranges into one text"),
    ),
    (
        Category::Text,
        "TEXTJOIN",
        "delimiter, ignore_empty, text1, …",
        tk("Joins texts with a separator between them"),
    ),
    (
        Category::Text,
        "LEFT",
        "text, [num_chars]",
        tk("Gives the first characters of a text"),
    ),
    (
        Category::Text,
        "RIGHT",
        "text, [num_chars]",
        tk("Gives the last characters of a text"),
    ),
    (
        Category::Text,
        "MID",
        "text, start_num, num_chars",
        tk("Gives characters from the middle of a text"),
    ),
    (
        Category::Text,
        "LEN",
        "text",
        tk("Counts the characters of a text"),
    ),
    (
        Category::Text,
        "TRIM",
        "text",
        tk("Takes extra spaces out of a text"),
    ),
    (
        Category::Text,
        "UPPER",
        "text",
        tk("Turns a text into capital letters"),
    ),
    (
        Category::Text,
        "LOWER",
        "text",
        tk("Turns a text into small letters"),
    ),
    (
        Category::Text,
        "PROPER",
        "text",
        tk("Gives every word a capital letter"),
    ),
    (
        Category::Text,
        "SUBSTITUTE",
        "text, old_text, new_text, [instance_num]",
        tk("Replaces text by other text"),
    ),
    (
        Category::Text,
        "REPLACE",
        "old_text, start_num, num_chars, new_text",
        tk("Replaces characters at a position"),
    ),
    (
        Category::Text,
        "FIND",
        "find_text, within_text, [start_num]",
        tk("Gives where a text starts in another (capitals matter)"),
    ),
    (
        Category::Text,
        "SEARCH",
        "find_text, within_text, [start_num]",
        tk("Gives where a text starts in another"),
    ),
    (
        Category::Text,
        "TEXT",
        "value, format_text",
        tk("Turns a number into text with a number format"),
    ),
    (
        Category::Text,
        "VALUE",
        "text",
        tk("Turns a text into a number"),
    ),
    (Category::Date, "TODAY", "", tk("Gives today's date")),
    (Category::Date, "NOW", "", tk("Gives the date and time now")),
    (
        Category::Date,
        "DATE",
        "year, month, day",
        tk("Makes a date from a year, month and day"),
    ),
    (
        Category::Date,
        "YEAR",
        "serial_number",
        tk("Gives the year of a date"),
    ),
    (
        Category::Date,
        "MONTH",
        "serial_number",
        tk("Gives the month of a date, 1 to 12"),
    ),
    (
        Category::Date,
        "DAY",
        "serial_number",
        tk("Gives the day of the month of a date"),
    ),
    (
        Category::Date,
        "WEEKDAY",
        "serial_number, [return_type]",
        tk("Gives the day of the week as a number"),
    ),
    (
        Category::Date,
        "DAYS",
        "end_date, start_date",
        tk("Counts the days between two dates"),
    ),
    (
        Category::Date,
        "DATEDIF",
        "start_date, end_date, unit",
        tk("Counts the days, months or years between two dates"),
    ),
    (
        Category::Date,
        "EDATE",
        "start_date, months",
        tk("Gives the date a number of months later"),
    ),
    (
        Category::Date,
        "EOMONTH",
        "start_date, months",
        tk("Gives the last day of a month"),
    ),
    (
        Category::Date,
        "NETWORKDAYS",
        "start_date, end_date, [holidays]",
        tk("Counts the working days between two dates"),
    ),
    (
        Category::Date,
        "WORKDAY",
        "start_date, days, [holidays]",
        tk("Gives the date a number of working days later"),
    ),
    (
        Category::Lookup,
        "XLOOKUP",
        "lookup_value, lookup_array, return_array, [if_not_found], …",
        tk("Finds a value in a range and gives the matching cell of another"),
    ),
    (
        Category::Lookup,
        "VLOOKUP",
        "lookup_value, table_array, col_index_num, [range_lookup]",
        tk("Finds a value in a table's first column and gives a cell of its row"),
    ),
    (
        Category::Lookup,
        "HLOOKUP",
        "lookup_value, table_array, row_index_num, [range_lookup]",
        tk("Finds a value in a table's first row and gives a cell of its column"),
    ),
    (
        Category::Lookup,
        "INDEX",
        "array, row_num, [column_num]",
        tk("Gives the cell at a row and column of a range"),
    ),
    (
        Category::Lookup,
        "MATCH",
        "lookup_value, lookup_array, [match_type]",
        tk("Gives the position of a value in a range"),
    ),
    (
        Category::Lookup,
        "FILTER",
        "array, include, [if_empty]",
        tk("Gives the rows of a range that meet a condition"),
    ),
    (
        Category::Lookup,
        "SORT",
        "array, [sort_index], [sort_order], [by_col]",
        tk("Gives a range sorted"),
    ),
    (
        Category::Lookup,
        "UNIQUE",
        "array, [by_col], [exactly_once]",
        tk("Gives each value of a range once"),
    ),
    (
        Category::Lookup,
        "OFFSET",
        "reference, rows, cols, [height], [width]",
        tk("Gives a range moved from a cell"),
    ),
    (
        Category::Lookup,
        "INDIRECT",
        "ref_text, [a1]",
        tk("Turns a text such as \"A1\" into a reference"),
    ),
    (
        Category::Lookup,
        "ROW",
        "[reference]",
        tk("Gives the row number of a cell"),
    ),
    (
        Category::Lookup,
        "COLUMN",
        "[reference]",
        tk("Gives the column number of a cell"),
    ),
    (
        Category::Financial,
        "PMT",
        "rate, nper, pv, [fv], [type]",
        tk("Gives the payment of a loan per period"),
    ),
    (
        Category::Financial,
        "PV",
        "rate, nper, pmt, [fv], [type]",
        tk("Gives what future payments are worth today"),
    ),
    (
        Category::Financial,
        "FV",
        "rate, nper, pmt, [pv], [type]",
        tk("Gives what an investment will be worth"),
    ),
    (
        Category::Financial,
        "NPV",
        "rate, value1, [value2], …",
        tk("Gives the net present value of cash flows"),
    ),
    (
        Category::Financial,
        "IRR",
        "values, [guess]",
        tk("Gives the rate of return of cash flows"),
    ),
    (
        Category::Financial,
        "RATE",
        "nper, pmt, pv, [fv], [type], [guess]",
        tk("Gives the interest rate per period"),
    ),
    (
        Category::Financial,
        "NPER",
        "rate, pmt, pv, [fv], [type]",
        tk("Gives the number of payments of a loan"),
    ),
    (
        Category::Info,
        "ISBLANK",
        "value",
        tk("Tells whether a cell is empty"),
    ),
    (
        Category::Info,
        "ISNUMBER",
        "value",
        tk("Tells whether a value is a number"),
    ),
    (
        Category::Info,
        "ISTEXT",
        "value",
        tk("Tells whether a value is text"),
    ),
    (
        Category::Info,
        "ISERROR",
        "value",
        tk("Tells whether a value is an error"),
    ),
    (
        Category::Info,
        "ISNA",
        "value",
        tk("Tells whether a value is #N/A"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn described_functions_exist() {
        for d in DESCRIBED {
            assert!(
                formula::function_names().iter().any(|n| n == d.1),
                "the engine has no {}",
                d.1
            );
            assert_eq!(DESCRIBED.iter().filter(|o| o.1 == d.1).count(), 1);
        }
        assert_eq!(functions().len(), formula::function_names().len());
        let sum = functions().iter().find(|f| f.name == "SUM").unwrap();
        assert_eq!(sum.syntax(), "SUM(number1, [number2], …)");
        let pi = functions().iter().find(|f| f.name == "PI").unwrap();
        assert_eq!(pi.syntax(), "PI()");
    }

    #[std::prelude::v1::test]
    fn functions_are_found_by_name_then_description() {
        let names = |category, typed| -> Vec<&str> {
            matching(functions(), category, typed, |s| {
                kantor_ui::i18n::indonesian(s).unwrap_or(s)
            })
            .into_iter()
            .map(|i| functions()[i].name)
            .collect()
        };
        let found = names(None, "=sum");
        assert_eq!(found[0], "SUM");
        assert!(found.contains(&"SUMIF"));
        let at = |n| found.iter().position(|f| *f == n);
        assert!(at("SUMIF") < at("DSUM"), "names starting with it first");
        // Words of either language.
        assert!(names(None, "loan").contains(&"PMT"));
        assert!(names(None, "pinjaman").contains(&"PMT"));
        let logical = names(Some(Category::Logical), "");
        assert!(logical.contains(&"IF") && !logical.contains(&"SUM"));
        assert_eq!(names(None, "").len(), functions().len());
        assert!(names(None, "no such function").is_empty());
    }
}
