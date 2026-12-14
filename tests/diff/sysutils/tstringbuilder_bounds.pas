program TStringBuilderBounds;

// Observe how the builder handles empty strings, buffer resizing and invalid ranges.
uses
  System.SysUtils;

procedure Check;
var
  SB: TStringBuilder;
  I, CaseIndex: Integer;
  C: Char;
begin
  C := '?';
  SB := TStringBuilder.Create(8);
  try
    WriteLn('empty: ', SB.Length, ' ', SB.Capacity, ' [', SB.ToString, ']');
    SB.Insert(0, 'abcd').Insert(4, '!').Remove(0, 0);
    WriteLn('end: ', SB.ToString);
    SB.Length := 2;
    WriteLn('short: ', SB.Length, ' [', SB.ToString, ']');
    SB.Length := 4;
    Write('long: ', SB.Length);
    for I := 0 to SB.Length - 1 do
      Write(' ', Ord(SB[I]));
    WriteLn;
    SB.Clear;
    SB.Append('abab');
    try
      SB.Replace('', 'x');
    except
      on E: Exception do
        WriteLn('empty old value error: ', E.ClassName);
    end;
    WriteLn('empty old value: ', SB.ToString);
    SB.Capacity := 4;
    WriteLn('smaller capacity: ', SB.Length, ' ', SB.Capacity, ' ', SB.ToString);
    for CaseIndex := 1 to 19 do
    begin
      Write(CaseIndex, ': ');
      try
        case CaseIndex of
          1: C := SB[-1];
          2: C := SB[SB.Length];
          3: SB[-1] := '!';
          4: SB[SB.Length] := '!';
          5: SB.Insert(-1, '?');
          6: SB.Insert(SB.Length + 1, '?');
          7: SB.Remove(-1, 1);
          8: SB.Remove(0, -1);
          9: SB.Remove(SB.Length + 1, 0);
          10: SB.Remove(SB.Length, 1);
          11: SB.Remove(1, SB.Length);
          12: SB.Length := -1;
          13: SB.Capacity := -1;
          14: SB.Capacity := 1;
          15: SB.Remove(SB.Length, 0);
          16: SB.Remove(-1, 0);
          17: SB.Insert(-1, '');
          18: SB.Insert(SB.Length + 1, '');
          19: SB.Replace('', '');
        end;
        WriteLn('ok');
      except
        on E: Exception do
          WriteLn(E.ClassName);
      end;
    end;
    WriteLn('after invalid ranges: ', SB.Length, ' ', SB.Capacity, ' ', SB.ToString);
    if C = '!' then
      WriteLn('read changed');
    SB.Clear;
    WriteLn('clear: ', SB.Length, ' ', SB.Capacity, ' [', SB.ToString, ']');
    SB.Length := 2;
    WriteLn('length after clear: ', Ord(SB[0]), ' ', Ord(SB[1]));
    SB.Clear;
    SB.Capacity := 0;
    WriteLn('zero capacity: ', SB.Capacity);
    SB.Append('abc');
    WriteLn('regrow: ', SB.Length, ' ', SB.Capacity, ' ', SB.ToString);
    SB.Length := 4;
    WriteLn('length within capacity: ', SB.Length, ' ', SB.Capacity, ' ', Ord(SB[3]));
    SB.Clear;
    SB.Capacity := 2;
    SB.Append('abc');
    WriteLn('append growth: ', SB.Capacity);
    SB.Capacity := 4;
    SB.Length := 5;
    WriteLn('length growth: ', SB.Capacity, ' ', Ord(SB[4]));
    SB.Capacity := 5;
    SB.Append(C);
    WriteLn('char growth: ', SB.Capacity, ' ', Ord(SB[5]));
    SB.Capacity := 10;
    SB.Insert(0, '12345');
    WriteLn('insert growth: ', SB.Capacity);
    SB.Replace('12345', '1234567890123456789');
    WriteLn('replace growth: ', SB.Capacity);
    SB.Clear;
    WriteLn('clear large: ', SB.Capacity);
  finally
    SB.Free;
  end;

  try
    SB := TStringBuilder.Create(-1);
    SB.Free;
    WriteLn('negative constructor: ok');
  except
    on E: Exception do
      WriteLn('negative constructor: ', E.ClassName);
  end;
end;

begin
  Check;
end.
