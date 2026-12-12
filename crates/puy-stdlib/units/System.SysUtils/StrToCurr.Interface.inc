// StrToCurr and TryStrToCurr (docs/spec/stdlib/System.SysUtils/StrToCurr.md): the exact
// Currency value of a decimal number, built without a Double in between.

type
  // What StrToCurr and TryStrToCurr accept beyond the default form: ccLeadingZeros, zeros
  // before the other digits of the integer part ('007.5' as 7.5).
  TCurrConvertOption = (ccLeadingZeros);
  TCurrConvertOptions = set of TCurrConvertOption;

// An optional '-', one or more digits, and optionally '.' with one to four digits, within the
// range of Currency. False and zero for any other text (spaces, '+', an exponent), and without
// ccLeadingZeros for a zero before the other digits of the integer part ('0.5' but not '007.5').
function TryStrToCurr(
  const S: string;
  out Value: Currency;
  Options: TCurrConvertOptions = []
): Boolean;
// TryStrToCurr, with EConvertError ('x' is not a valid currency value) for a text it rejects.
function StrToCurr(const S: string; Options: TCurrConvertOptions = []): Currency;
