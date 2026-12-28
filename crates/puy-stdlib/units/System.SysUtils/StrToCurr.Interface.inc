// StrToCurr and TryStrToCurr (docs/spec/stdlib/System.SysUtils/StrToCurr.md): the exact
// Currency value of a decimal number, built without a Double in between.

type
  /// What `StrToCurr` and `TryStrToCurr` accept beyond their default form: `ccLeadingZeros`, zeros
  /// before the other digits of the integer part (`007.5` as 7.5).
  TCurrConvertOption = (ccLeadingZeros);
  TCurrConvertOptions = set of TCurrConvertOption;

/// `StrToCurr` that returns `False`, with `Value` 0, instead of raising.
function TryStrToCurr(
  const S: string;
  out Value: Currency;
  Options: TCurrConvertOptions = []
): Boolean;
/// The exact value of a decimal number, without the rounding of a `Double` in between: an optional
/// `-`, digits, and optionally `.` with one to four digits. Raises `EConvertError` for any other
/// text (spaces, `+`, an exponent, a fifth decimal, `007.5` without `ccLeadingZeros`) and outside
/// the range of `Currency`.
function StrToCurr(const S: string; Options: TCurrConvertOptions = []): Currency;
