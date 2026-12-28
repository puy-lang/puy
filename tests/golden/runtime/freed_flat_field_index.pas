program FreedFlatFieldIndex;

// The instance is checked before the index of a read is evaluated (objects.md 14.4), also when it
// was freed: the index expression does not run, and an index out of range is not reported.

uses
  System.SysUtils;

type
  TNode = class
    Counts: array[0..3] of Integer;
  end;

function IndexOf(I: Integer): Integer;
begin
  Write('[index] ');
  Result := I;
end;

var
  N: TNode;
begin
  N := TNode.Create;
  WriteLn(N.Counts[IndexOf(1)]);
  N.Free;
  for var I := 3 to 4 do
    try
      WriteLn(N.Counts[IndexOf(I)]);
    except
      on E: Exception do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
end.
