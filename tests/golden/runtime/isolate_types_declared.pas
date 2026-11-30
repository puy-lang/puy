program IsolateTypesDeclared;

// The types of `Puy.Isolates` and `Puy.Collections` are declared (M5-91): `TIsolateProc` and
// `TIsolateFunc<T>` are anonymous method types, `TShared<T>` holds a frozen value (M5-93), and
// the frozen collections are empty at their default value (M5-94).

uses
  System.SysUtils, Puy.Isolates, Puy.Collections;

type
  TConfig = record
    Name: string;
  end;

procedure Hello;
begin
  WriteLn('hello');
end;

var
  P: TIsolateProc;
  F: TIsolateFunc<Integer>;
  S: TShared<TConfig>;
  D: TFrozenDictionary<string, Integer>;
  E: EIsolateError;

begin
  P := Hello;
  P();
  F := function: Integer begin Result := 7 end;
  WriteLn(F());
  S := TShared<TConfig>.Create(Default(TConfig));
  WriteLn(S.IsEmpty, ' [', S.Value.Name, ']');
  WriteLn(D.Count);
  E := EIsolateError.Create('boom');
  WriteLn(E.Message, ' [', E.OriginalClassName, ']');
end.
