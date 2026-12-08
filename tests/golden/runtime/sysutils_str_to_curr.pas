program SysUtilsStrToCurr;

// StrToCurr and TryStrToCurr: the exact Currency of a decimal text (the last digits of the
// limits stay, as they would not through a Double), the texts refused by default and with
// ccLeadingZeros, and the EConvertError of StrToCurr.
uses System.SysUtils;

// TryStrToCurr on each text, by default and with ccLeadingZeros: the value or 'no'.
procedure Tries;
var
  V: Currency;
begin
  var Texts: TArray<string> := ['0', '-0', '12.5', '0.0001', '-0.0001', '1.2345', '1.23456',
    '007.5', '-007.5', '00', '0.5', '922337203685477.5807', '922337203685477.5808',
    '-922337203685477.5808', '-922337203685477.5809', '0922337203685477.5807',
    '9223372036854775807', '1e2', '+1', ' 1', '1 ', '1.', '.5', '-', '', '1,5', '１'];
  for var S in Texts do
  begin
    Write('  ''', S, '''');
    if TryStrToCurr(S, V) then
      Write(' ', V:0:4)
    else
      Write(' no');
    if TryStrToCurr(S, V, [TCurrConvertOption.ccLeadingZeros]) then
      Write(' ', V:0:4)
    else
      Write(' no');
    WriteLn;
  end;
end;

// StrToCurr on one text: the value, or the class, message and Value of the exception.
procedure Convert(const S: string; Options: TCurrConvertOptions = []);
begin
  try
    WriteLn('  ', StrToCurr(S, Options):0:4);
  except
    on E: EConvertError do
      WriteLn('  ', E.ClassName, ': ', E.Message, ' (Value: ', Length(E.Value), ' chars)');
  end;
end;

begin
  WriteLn('TryStrToCurr:');
  Tries;
  WriteLn('StrToCurr:');
  Convert('-922337203685477.5808');
  Convert('007.5');
  Convert('007.5', [TCurrConvertOption.ccLeadingZeros]);
  Convert('1.5e3');
  Convert(StringOfChar('9', 120));
  // The failing value is still 0 after TryStrToCurr
  var V: Currency := 3;
  WriteLn(TryStrToCurr('x', V), ' ', V:0:4);
end.
