program BytesCopyLentRange;

// TBytesStream.Read into a range of a buffer that holds lent elements raises EAliasError (from
// BytesCopy) naming the first lent element of the range, whichever loan is the newest; a range
// beside the lent elements is written (docs/spec/bytecode.md 2.22, I109).

uses
  System.SysUtils, System.Classes;

var
  B: TBytes;
  S: TBytesStream;

procedure Show(const What: string; Dst, Count: Integer);
begin
  S.Position := 0;
  try
    S.Read(B, Dst, Count);
    WriteLn(What, ' read ', B[Dst]);
  except
    on E: EAliasError do
      WriteLn(What, ' ', E.ClassName, ': ', E.Message);
  end;
end;

procedure Inner(var X: Byte);
begin
  Show('all', 0, 8);
  Show('upper', 3, 5);
  Show('lower', 0, 4);
  Show('between', 3, 2);
  Show('after', 6, 2);
end;

procedure Outer(var X: Byte);
begin
  // The newer loan holds element 2, the older one element 5
  Inner(B[2]);
end;

var
  Data: TBytes;
  I: Integer;
begin
  SetLength(B, 8);
  SetLength(Data, 8);
  for I := 0 to 7 do
    Data[I] := 7 + I;
  S := TBytesStream.Create(Data);
  Outer(B[5]);
end.
