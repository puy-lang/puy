// puy-test: memory-limit=512k
program StdlibTArrayMemoryLimit;

// Writing over a range of elements that hold references takes room for the range: when there is
// none, TArray.Copy<T> and TArray.Fill<T> raise EOutOfMemory and the array stays as it was
// (collections.md 10.4). Plain elements need no room.

uses System.SysUtils, System.Generics.Collections;

const
  N = 40000;

procedure Strings;
var
  S: TArray<string>;
begin
  SetLength(S, N);
  S[0] := 'first';
  S[N - 1] := 'last';
  try
    TArray.Fill<string>(S, 'x');
    WriteLn('filled');
  except
    on E: EOutOfMemory do
      WriteLn('Fill: ', E.Message);
  end;
  try
    TArray.Copy<string>(S, S, 1, 0, N - 1);
    WriteLn('copied');
  except
    on E: EOutOfMemory do
      WriteLn('Copy: ', E.Message);
  end;
  WriteLn('[', S[0], '] [', S[1], '] [', S[N - 1], ']');
  TArray.Copy<string>(S, S, 0, 1, 100);
  WriteLn('[', S[0], '] [', S[1], '] [', S[2], ']');
end;

procedure Numbers;
var
  Q: TArray<Int64>;
begin
  SetLength(Q, N);
  TArray.Fill<Int64>(Q, 7);
  TArray.Copy<Int64>(Q, Q, 0, 1, N - 1);
  WriteLn(Q[0], ' ', Q[N - 1]);
end;

begin
  Strings;
  Numbers;
end.
