program TStringBuilderCase;

// Exercise the fluent API, UTF-16 indexing and conversions through SysUtils.
uses
  System.SysUtils;

procedure Check;
var
  SB: TStringBuilder;
  S: string;
  C: Char;
  I: Integer;
  Big: Int64;
  RealValue: Double;
  Flag: Boolean;
begin
  SB := TStringBuilder.Create;
  try
    WriteLn(SB.Length, ' [', SB.ToString, ']');
    S := 'v=';
    C := '!';
    I := -17;
    Big := 4294967296;
    RealValue := 1.25;
    Flag := True;
    WriteLn(SB.Append(S).Append(I).Append(C).Append(Big) = SB);
    WriteLn(SB.ToString);
    SB.Clear;
    SB.Append(RealValue).Append(Flag).Append(False);
    WriteLn(
      SB.ToString =
          FloatToStr(RealValue) + BoolToStr(Flag, True) +
          BoolToStr(False, True)
    );
    SB.Clear;
    SB.Append('a').AppendLine.AppendLine('b').AppendFormat('%s:%d', ['c', 3]);
    WriteLn(SB.ToString = 'a' + sLineBreak + 'b' + sLineBreak + 'c:3');
  finally
    SB.Free;
  end;

  SB := TStringBuilder.Create(40);
  try
    WriteLn(SB.Length, ' ', SB.Capacity);
    SB.Capacity := 50;
    WriteLn(SB.Capacity);
  finally
    SB.Free;
  end;

  SB := TStringBuilder.Create('a' + #$D83D#$DE00 + 'a');
  try
    WriteLn(SB.Length, ' ', Ord(SB.Chars[1]), ' ', Ord(SB[2]));
    SB.Chars[0] := 'x';
    SB[3] := 'x';
    SB.Insert(0, 'xx').Remove(3, 2).Replace('x', 'yz');
    WriteLn(SB.ToString);
    S := SB.ToString;
    SB[0] := '!';
    WriteLn(S, ' ', SB.ToString);
  finally
    SB.Free;
  end;
end;

begin
  Check;
end.
