program DumpRecordPlaceCopy;

// The code of a flat place assigned whole from another of the same type (bytecode.md 2.8;
// M5-278): the target's indices, the source's cursor, the target's checks and cursor, then one
// `AggCopy` (no `AggLoad` into a temporary, no `AggStore`, no `Release`); a value that is not a
// place (a call) still goes through a register.

type
  TItem = record
    Name: string;
    N: Integer;
  end;
  THolder = class
    R: TItem;
    P: array[0..1] of TItem;
  end;

function Make: TItem;
begin
  Result := Default(TItem);
  Result.N := 1;
end;

procedure CopyAll(H: THolder; L: TArray<TItem>; I, J: Integer);
begin
  H.R := L[I];
  L[J] := H.R;
  H.P[J] := L[I];
  L[I] := Make;
end;

var
  H: THolder;

begin
  H := THolder.Create;
  CopyAll(H, [Default(TItem)], 0, 0);
  H.Free;
end.
