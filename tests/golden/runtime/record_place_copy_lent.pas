program RecordPlaceCopyLent;

// A flat place assigned whole from another (copied place to place; bytecode.md 2.8): copying
// from a place lent to a `var` parameter, or into one, is an `EAliasError` as reading it into a
// register and writing that would be, and leaves the target as it was.

uses
  System.SysUtils;

type
  TItem = record
    Name: string;
    Tags: TArray<Integer>;
  end;
  THolder = class
    R: TItem;
  end;

var
  L: TArray<TItem>;
  H: THolder;

procedure FromLent(var It: TItem);
begin
  try
    H.R := L[0];
  except
    on E: EAliasError do
      WriteLn('from: ', E.Message);
  end;
end;

procedure IntoLent(var It: TItem);
begin
  try
    L[1] := L[0];
  except
    on E: EAliasError do
      WriteLn('into: ', E.Message);
  end;
end;

procedure FromLentField(var Tags: TArray<Integer>);
begin
  try
    H.R := L[0];
  except
    on E: EAliasError do
      WriteLn('field: ', E.Message);
  end;
end;

begin
  SetLength(L, 2);
  L[0].Name := 'zero';
  L[1].Name := 'one';
  H := THolder.Create;
  try
    H.R.Name := 'old';
    FromLent(L[0]);
    WriteLn(H.R.Name);
    IntoLent(L[1]);
    WriteLn(L[1].Name);
    FromLentField(L[0].Tags);
    WriteLn(H.R.Name);
    H.R := L[0];
    WriteLn(H.R.Name);
  finally
    H.Free;
  end;
end.
