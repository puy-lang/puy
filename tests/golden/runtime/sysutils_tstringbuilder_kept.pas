program SysUtilsTStringBuilderKept;

// The code units a TStringBuilder keeps within its capacity past the end of its content (after
// a shrink, a removal, a replacement, an insertion, a clear) come back when Length grows again,
// and the positions past them are #0.
uses
  System.SysUtils;

procedure Show(const Step: string; SB: TStringBuilder);
var
  L, I: Integer;
begin
  L := SB.Length;
  Write(Step, ': ', L, ' ', SB.Capacity, ' [', SB.ToString, '] ');
  SB.Length := SB.Capacity;
  for I := L to SB.Length - 1 do
    if SB[I] = #0 then
      Write('.')
    else
      Write(SB[I]);
  SB.Length := L;
  WriteLn(' [', SB.ToString, ']');
end;

procedure Check;
var
  SB: TStringBuilder;
  S: string;
begin
  SB := TStringBuilder.Create(8);
  try
    SB.Append('abcdefgh');
    SB.Remove(2, 3);
    Show('remove', SB);
    SB.Replace('fgh', 'X');
    Show('replace', SB);
    SB.Insert(0, '12');
    Show('insert', SB);
    SB.Length := 2;
    Show('shrink', SB);
    SB.Append('Z');
    Show('append', SB);
    SB.Append('é');
    Show('append non-ASCII', SB);
    SB.Length := 6;
    Show('grow', SB);
    SB.Length := 3;
    SB.Capacity := 5;
    Show('smaller capacity', SB);
    SB.Capacity := 9;
    Show('larger capacity', SB);
    SB.Append('pqrstuvwxyz');
    Show('append growth', SB);
    SB.Clear;
    Show('clear', SB);
    SB.Append('ab');
    SB.Length := 4;
    Show('grow after clear', SB);
    SB[1] := 'ü';
    S := SB.ToString;
    SB.Append('!');
    SB[0] := '?';
    WriteLn('to string: [', S, '] [', SB.ToString, ']');
    SB.Clear;
    SB.Append('x');
    SB.Clear;
    Show('clear twice', SB);
    SB.Append('ab').Append('c');
    Show('append over kept', SB);
    SB.Append('0123456789ABCDEF');
    Show('append past kept', SB);
    SB.Remove(SB.Length - 2, 2);
    Show('remove at end', SB);
    SB.Remove(1, 2);
    Show('remove inside', SB);
    SB.Append('+');
    Show('append char over kept', SB);
    SB.Length := SB.Length - 1;
    SB.Insert(1, '[]');
    Show('insert over kept', SB);
  finally
    SB.Free;
  end;
end;

begin
  Check;
end.
