// ===== StrToCurr (docs/spec/stdlib/System.SysUtils/StrToCurr.md) =====

const
  // The whole part of High(Currency) (922337203685477.5807).
  CurrMaxWhole = 922337203685477;

function TryStrToCurr(const S: string; out Value: Currency; Options: TCurrConvertOptions): Boolean;
begin
  Value := 0;
  var N := Length(S);
  var I := 1;
  var Negative := (N > 0) and (S[1] = '-');
  if Negative then
    Inc(I);
  var Start := I;
  var Whole: Int64 := 0;
  while (I <= N) and (S[I] >= '0') and (S[I] <= '9') do
  begin
    // Checked before the next digit so Whole * 10 never leaves Int64
    if Whole > CurrMaxWhole then
      Exit(False);
    Whole := Whole * 10 + (Ord(S[I]) - Ord('0'));
    Inc(I);
  end;
  if (I = Start) or (Whole > CurrMaxWhole) then
    Exit(False);
  if not (TCurrConvertOption.ccLeadingZeros in Options) and (I - Start > 1) and
      (S[Start] = '0') then
    Exit(False);
  var Fraction: Int64 := 0;
  if (I <= N) and (S[I] = '.') then
  begin
    Inc(I);
    var Digits := 0;
    while (I <= N) and (S[I] >= '0') and (S[I] <= '9') do
    begin
      if Digits = 4 then
        Exit(False);
      Fraction := Fraction * 10 + (Ord(S[I]) - Ord('0'));
      Inc(Digits);
      Inc(I);
    end;
    if Digits = 0 then
      Exit(False);
    while Digits < 4 do
    begin
      Fraction := Fraction * 10;
      Inc(Digits);
    end;
  end;
  if I <= N then
    Exit(False);
  // The whole part of High(Currency) takes a fraction up to .5807, that of Low(Currency) .5808.
  if (Whole = CurrMaxWhole) and
      ((Fraction > 5808) or ((Fraction = 5808) and not Negative)) then
    Exit(False);
  // Built from Currency values only (a Double in between would lose the last digits), taking
  // the sign before subtracting the fraction so Low(Currency) never passes through a positive
  // value outside the range.
  var Part := Currency(Fraction) / 10000;
  Value := Whole;
  if Negative then
    Value := -Value - Part
  else
    Value := Value + Part;
  Result := True;
end;

function StrToCurr(const S: string; Options: TCurrConvertOptions): Currency;
begin
  if not TryStrToCurr(S, Result, Options) then
    RaiseConvertError(S, 'currency value');
end;
