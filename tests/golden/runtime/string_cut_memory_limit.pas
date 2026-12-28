// puy-test: memory-limit=64k
program StringCutMemoryLimit;

// Cutting the end off a string whose place holds the only reference allocates nothing for the
// result, so it works when what is left of the memory limit could not hold a new value; a shared
// string needs a new one and is EOutOfMemory, unchanged (types.md 9.1, semantics.md 3.5).

uses System.SysUtils;

procedure Alone;
var
  S: string;
begin
  S := StringOfChar('x', 40000);
  SetLength(S, 39000);
  Delete(S, 38001, MaxInt);
  WriteLn(Length(S));
end;

procedure AloneUtf8;
var
  U: UTF8String;
begin
  SetLength(U, 40000);
  SetLength(U, 39000);
  Delete(U, 38001, MaxInt);
  WriteLn(Length(U));
end;

procedure Shared;
var
  S, T: string;
begin
  S := StringOfChar('x', 40000);
  T := S;
  try
    SetLength(S, 39000);
  except
    on E: EOutOfMemory do WriteLn(E.Message, ' ', Length(S), ' ', Length(T));
  end;
end;

begin
  Alone;
  AloneUtf8;
  Shared;
end.
