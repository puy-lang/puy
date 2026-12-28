program Int64Conversions;

// Compare both conversions with StrToInt64, including its rejection of trailing spaces.
uses System.SysUtils;

procedure Check(const S: string);
var
  V: Int64;
begin
  try
    Write(StrToInt64(S));
  except
    on E: EConvertError do Write('error');
  end;
  V := 42;
  Write(' ', StrToInt64Def(S, 5000000000), ' ');
  Write(TryStrToInt64(S, V));
  WriteLn(' ', V);
end;

begin
  Check('-9223372036854775808');
  Check('9223372036854775807');
  Check('-9223372036854775809');
  Check('9223372036854775808');
  Check('');
  Check('   ');
  Check(' '#9'+0');
  Check('1 ');
  Check('-$100000000');
  Check('$');
end.
